use std::path::PathBuf;

/// Visible time window for each zoom level.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ZoomLevel {
    Overview, // 15 min
    Wide,     // 5 min
    Default,  // 30s
    Detail,   // 10s
    Max,      // 3s
}

impl ZoomLevel {
    pub fn window_ms(&self) -> f64 {
        match self {
            ZoomLevel::Overview => 900_000.0,
            ZoomLevel::Wide => 300_000.0,
            ZoomLevel::Default => 30_000.0,
            ZoomLevel::Detail => 10_000.0,
            ZoomLevel::Max => 3_000.0,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            ZoomLevel::Overview => "15m",
            ZoomLevel::Wide => "5m",
            ZoomLevel::Default => "30s",
            ZoomLevel::Detail => "10s",
            ZoomLevel::Max => "3s",
        }
    }
}

impl Default for ZoomLevel {
    fn default() -> Self {
        ZoomLevel::Detail
    }
}

/// Waveform peak data: (min, max) amplitude per 50ms bucket.
#[derive(Debug, Clone)]
pub struct WaveformData {
    /// Index i = time range [i*50ms, (i+1)*50ms).
    pub peaks: Vec<(f32, f32)>,
    pub duration_ms: u64,
    /// Global max absolute amplitude — used to normalize display to full height.
    pub max_peak: f32,
}

impl WaveformData {
    /// Resample peaks for a visible range into exactly `pixel_count` values.
    pub fn peaks_for_range(
        &self,
        start_ms: f64,
        end_ms: f64,
        pixel_count: usize,
    ) -> Vec<(f32, f32)> {
        if self.peaks.is_empty() || pixel_count == 0 {
            return vec![(0.0, 0.0); pixel_count];
        }
        let ms_per_px = (end_ms - start_ms) / pixel_count as f64;
        (0..pixel_count)
            .map(|i| {
                let t0 = start_ms + i as f64 * ms_per_px;
                let t1 = t0 + ms_per_px;
                let b0 = ((t0 / 50.0).floor() as usize).min(self.peaks.len().saturating_sub(1));
                let b1 = ((t1 / 50.0).ceil() as usize).min(self.peaks.len());
                let end = b1.max(b0 + 1).min(self.peaks.len());
                let slice = &self.peaks[b0..end];
                let lo = slice.iter().map(|(l, _)| *l).fold(f32::MAX, f32::min);
                let hi = slice.iter().map(|(_, h)| *h).fold(f32::MIN, f32::max);
                (
                    if lo == f32::MAX { 0.0 } else { lo },
                    if hi == f32::MIN { 0.0 } else { hi },
                )
            })
            .collect()
    }
}

/// VAD (voice activity detection) segment.
#[derive(Debug, Clone)]
pub struct VadSegment {
    pub start_ms: u64,
    pub end_ms: u64,
    /// Confidence 0.0–1.0, derived from SNR.
    /// Maps to waveform colours:
    ///   > 0.80 → dark blue  (high confidence)
    ///   > 0.55 → mid blue   (moderate confidence)
    ///   else   → light blue (low confidence)
    pub confidence: f32,
}

// ─────────────────────────────────────────────────────────────────────────────
// VAD pipeline: WebRTC VAD → RNNoise → Silero
// ─────────────────────────────────────────────────────────────────────────────

/// Full 3-stage VAD pipeline.
///
/// 1. WebRTC VAD  — gates obvious silence (skips ~80% of Silero calls).
/// 2. RNNoise     — denoises speech windows before Silero inference.
/// 3. Silero VAD  — neural VAD via voice_activity_detector; per-chunk confidence.
pub fn run_vad(wav_path: &PathBuf) -> anyhow::Result<Vec<VadSegment>> {
    use voice_activity_detector::VoiceActivityDetector;

    let mut reader = hound::WavReader::open(wav_path)?;
    let rate = reader.spec().sample_rate; // expected 48 000
    let samples_i16: Vec<i16> = reader.samples::<i16>().collect::<Result<_, _>>()?;

    if samples_i16.is_empty() {
        return Ok(vec![]);
    }

    // Stage 1: WebRTC VAD gate — per-30 ms frame.
    let gate = webrtc_gate(&samples_i16, rate);

    // Stage 2: RNNoise denoise → f32 normalised at 48 kHz.
    let samples_f32 = rnnoise_denoise(&samples_i16);

    // Stage 3: Downsample to 16 kHz, run Silero.
    let samples_16k: Vec<f32> = samples_f32.iter().step_by(3).copied().collect();

    const CHUNK: usize = 512; // 32 ms @ 16 kHz
    let n_chunks = samples_16k.len() / CHUNK;

    let mut vad = VoiceActivityDetector::builder()
        .sample_rate(16000)
        .chunk_size(CHUNK)
        .build()
        .map_err(|e| anyhow::anyhow!("VAD init failed: {e}"))?;

    let mut confidences = Vec::with_capacity(n_chunks);
    for chunk_i in 0..n_chunks {
        // Map 32 ms Silero chunk → nearest 30 ms WebRTC frame.
        let mask_i = (chunk_i as f64 * 32.0 / 30.0) as usize;
        if !gate.get(mask_i).copied().unwrap_or(true) {
            confidences.push(0.0f32);
            continue;
        }
        let start = chunk_i * CHUNK;
        let prob = vad.predict(samples_16k[start..start + CHUNK].iter().copied());
        confidences.push(prob);
    }

    let above = confidences.iter().filter(|&&v| v > 0.5).count();
    eprintln!("[silero] chunks={}, above_0.5={}, max={:.3}",
        n_chunks, above,
        confidences.iter().cloned().fold(0.0f32, f32::max));

    let result = merge_segments(&confidences, CHUNK, 16_000)?;
    eprintln!("[silero] segments={}", result.len());
    Ok(result)
}

// ─────────────────────────────────────────────────────────────────────────────
// Stage 1: WebRTC VAD
// ─────────────────────────────────────────────────────────────────────────────

/// Returns one bool per 30 ms frame: `true` = possibly speech.
fn webrtc_gate(samples: &[i16], rate: u32) -> Vec<bool> {
    use webrtc_vad::{Vad, VadMode};
    let Ok(mut vad) = Vad::new(rate as i32) else {
        let n = samples.len() / (rate as usize * 30 / 1_000);
        return vec![true; n];
    };
    let _ = vad.fvad_set_mode(VadMode::Aggressive);
    let frame_len = rate as usize * 30 / 1_000; // 1440 samples @ 48 kHz
    samples
        .chunks(frame_len)
        .map(|frame| {
            if frame.len() == frame_len {
                vad.is_voice_segment(frame).unwrap_or(false)
            } else {
                false
            }
        })
        .collect()
}

// ─────────────────────────────────────────────────────────────────────────────
// Stage 2: RNNoise (nnnoiseless)
// ─────────────────────────────────────────────────────────────────────────────

/// Denoise 48 kHz i16 audio.  Returns denoised f32 normalised to [-1, 1].
fn rnnoise_denoise(samples: &[i16]) -> Vec<f32> {
    use nnnoiseless::DenoiseState;
    const FRAME: usize = nnnoiseless::FRAME_SIZE; // 480 samples @ 48 kHz

    let n = samples.len();
    let mut out = vec![0.0f32; n];
    let mut state = Box::new(DenoiseState::new());
    let mut in_buf = [0.0f32; FRAME];
    let mut out_buf = [0.0f32; FRAME];

    for (i, chunk) in samples.chunks(FRAME).enumerate() {
        for (j, x) in in_buf.iter_mut().enumerate() {
            *x = if j < chunk.len() { chunk[j] as f32 } else { 0.0 };
        }
        state.process_frame(&mut out_buf, &in_buf);
        let base = i * FRAME;
        let write_len = chunk.len().min(FRAME);
        for k in 0..write_len {
            out[base + k] = out_buf[k] / 32_768.0;
        }
    }
    out
}

/// Merge per-chunk confidences into `VadSegment` list.
fn merge_segments(
    confidences: &[f32],
    chunk_samples: usize,
    rate_16k: u32,
) -> anyhow::Result<Vec<VadSegment>> {
    let chunk_ms = chunk_samples as u64 * 1_000 / rate_16k as u64; // 32 ms
    let threshold = 0.5f32;
    let gap_chunks = 10usize; // ~320 ms gap tolerance
    let min_chunks = 5usize; // ~160 ms minimum segment

    let mut segments = Vec::new();
    let n = confidences.len();
    let mut i = 0;

    while i < n {
        if confidences[i] < threshold {
            i += 1;
            continue;
        }
        let start = i;
        let mut end = i + 1;
        while end < n {
            if confidences[end] >= threshold {
                end += 1;
            } else {
                let gap_end = (end + gap_chunks).min(n);
                if confidences[end..gap_end].iter().any(|&v| v >= threshold) {
                    end += 1;
                } else {
                    break;
                }
            }
        }
        if end - start >= min_chunks {
            let avg = confidences[start..end].iter().sum::<f32>() / (end - start) as f32;
            segments.push(VadSegment {
                start_ms: start as u64 * chunk_ms,
                end_ms: end as u64 * chunk_ms,
                confidence: avg.clamp(0.0, 1.0),
            });
        }
        i = end;
    }

    Ok(segments)
}

/// Extract mono 48kHz WAV from video using ffmpeg.
/// `audio_stream` selects which audio stream to extract (0-based); None = default stream.
/// Returns path to temp WAV file.
pub fn extract_audio(video_path: &PathBuf, audio_stream: Option<usize>) -> anyhow::Result<PathBuf> {
    let out = std::env::temp_dir().join("gsubtitler_waveform.wav");
    let map_arg = audio_stream.map(|n| format!("a:{}", n));
    let mut args = vec![
        "-y".to_string(),
        "-i".to_string(),
        video_path.to_str().unwrap_or("").to_string(),
    ];
    if let Some(ref map) = map_arg {
        args.push("-map".to_string());
        args.push(map.clone());
    } else {
        args.push("-vn".to_string());
    }
    args.extend([
        "-ac".to_string(),
        "1".to_string(),
        "-ar".to_string(),
        "48000".to_string(),
        "-acodec".to_string(),
        "pcm_s16le".to_string(),
        out.to_str().unwrap().to_string(),
    ]);
    let status = std::process::Command::new("ffmpeg")
        .args(&args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    if !status.success() {
        anyhow::bail!("ffmpeg exited with status {}", status);
    }
    Ok(out)
}

/// Compute waveform peaks (50ms buckets) from a 16-bit mono WAV file.
pub fn compute_peaks(wav_path: &PathBuf) -> anyhow::Result<WaveformData> {
    let mut reader = hound::WavReader::open(wav_path)?;
    let rate = reader.spec().sample_rate;
    let bucket = (rate as usize * 50) / 1000; // samples per 50ms bucket

    let mut peaks: Vec<(f32, f32)> = Vec::new();
    let mut lo = f32::MAX;
    let mut hi = f32::MIN;
    let mut n = 0usize;
    let mut total = 0u64;

    for s in reader.samples::<i16>() {
        let v = s? as f32 / 32768.0;
        if v < lo {
            lo = v;
        }
        if v > hi {
            hi = v;
        }
        n += 1;
        total += 1;
        if n >= bucket {
            peaks.push((
                if lo == f32::MAX { 0.0 } else { lo },
                if hi == f32::MIN { 0.0 } else { hi },
            ));
            lo = f32::MAX;
            hi = f32::MIN;
            n = 0;
        }
    }
    // Flush last partial bucket
    if n > 0 {
        peaks.push((
            if lo == f32::MAX { 0.0 } else { lo },
            if hi == f32::MIN { 0.0 } else { hi },
        ));
    }

    let max_peak = peaks
        .iter()
        .map(|(lo, hi)| lo.abs().max(hi.abs()))
        .fold(0.0f32, f32::max)
        .max(0.001); // avoid division by zero

    Ok(WaveformData {
        peaks,
        duration_ms: if rate > 0 { total * 1000 / rate as u64 } else { 0 },
        max_peak,
    })
}
