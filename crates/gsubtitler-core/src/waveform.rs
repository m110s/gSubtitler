use std::path::PathBuf;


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

/// What the analysis reports while it runs.
pub enum Step {
    /// The waveform is ready (the speech takes several times longer).
    Waveform(WaveformData),
    /// Part of the speech detection that is done, 0–1.
    Speech(f32),
}

/// Combined analysis: reads WAV once, computes waveform peaks AND runs VAD pipeline.
/// Avoids double file read that the old separate calls required.
pub fn analyze(
    wav_path: &PathBuf,
    use_rnnoise: bool,
    n_threads: usize,
    is_current: &dyn Fn() -> bool,
    on_step: &dyn Fn(Step),
) -> anyhow::Result<(WaveformData, Vec<VadSegment>)> {
    use voice_activity_detector::VoiceActivityDetector;

    // ── Read WAV once ────────────────────────────────────────────────────────
    let t_read = std::time::Instant::now();
    let mut reader = hound::WavReader::open(wav_path)?;
    let rate = reader.spec().sample_rate;
    let samples_i16: Vec<i16> = reader.samples::<i16>().collect::<Result<_, _>>()?;
    app_log!("[timing]   read WAV:        {:.2}s  ({} samples @ {}Hz)",
        t_read.elapsed().as_secs_f64(), samples_i16.len(), rate);

    if samples_i16.is_empty() {
        anyhow::bail!("WAV file is empty");
    }

    // ── Peaks (in-memory, stride-3 ≈ 16kHz effective) ───────────────────────
    let t_peaks = std::time::Instant::now();
    let waveform = compute_peaks_from_samples(&samples_i16, rate);
    app_log!("[timing]   compute_peaks:   {:.2}s", t_peaks.elapsed().as_secs_f64());
    on_step(Step::Waveform(waveform.clone()));

    // ── Stage 1: WebRTC VAD gate ─────────────────────────────────────────────
    let t1 = std::time::Instant::now();
    let gate = webrtc_gate(&samples_i16, rate);
    app_log!("[timing]   vad webrtc gate: {:.2}s", t1.elapsed().as_secs_f64());

    // ── Stage 2: RNNoise denoise (optional, parallel) ────────────────────────
    let t2 = std::time::Instant::now();
    let samples_f32: Vec<f32> = if use_rnnoise {
        let s = rnnoise_denoise_parallel(&samples_i16, n_threads);
        app_log!("[timing]   vad rnnoise:     {:.2}s  ({} threads)", t2.elapsed().as_secs_f64(), n_threads);
        s
    } else {
        app_log!("[timing]   vad rnnoise:     skipped");
        samples_i16.iter().map(|&s| s as f32 / 32_768.0).collect()
    };

    // ── Stage 3: Downsample to 16kHz, run Silero ─────────────────────────────
    let t3 = std::time::Instant::now();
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
        if chunk_i % 512 == 0 {
            if !is_current() {
                anyhow::bail!("cancelled");
            }
            on_step(Step::Speech(chunk_i as f32 / n_chunks as f32));
        }
        let mask_i = (chunk_i as f64 * 32.0 / 30.0) as usize;
        if !gate.get(mask_i).copied().unwrap_or(true) {
            confidences.push(0.0f32);
            continue;
        }
        let start = chunk_i * CHUNK;
        let prob = vad.predict(samples_16k[start..start + CHUNK].iter().copied());
        confidences.push(prob);
    }

    let above_50 = confidences.iter().filter(|&&v| v > 0.50).count();
    let above_70 = confidences.iter().filter(|&&v| v > 0.70).count();
    let above_90 = confidences.iter().filter(|&&v| v > 0.90).count();
    let avg_conf = if n_chunks > 0 { confidences.iter().sum::<f32>() / n_chunks as f32 } else { 0.0 };
    let max_conf = confidences.iter().cloned().fold(0.0f32, f32::max);
    app_log!("[timing]   vad silero:      {:.2}s", t3.elapsed().as_secs_f64());
    app_log!("[silero]   chunks total:    {}", n_chunks);
    app_log!("[silero]   speech >0.50:    {} ({:.1}%)", above_50, above_50 as f32 / n_chunks as f32 * 100.0);
    app_log!("[silero]   speech >0.70:    {} ({:.1}%)", above_70, above_70 as f32 / n_chunks as f32 * 100.0);
    app_log!("[silero]   speech >0.90:    {} ({:.1}%)", above_90, above_90 as f32 / n_chunks as f32 * 100.0);
    app_log!("[silero]   avg confidence:  {:.3}  max: {:.3}", avg_conf, max_conf);

    let t4 = std::time::Instant::now();
    let segments = merge_segments(&confidences, CHUNK, 16_000)?;
    let seg_dur_avg = if !segments.is_empty() {
        segments.iter().map(|s| s.end_ms - s.start_ms).sum::<u64>() / segments.len() as u64
    } else { 0 };
    app_log!("[timing]   vad merge:       {:.2}s", t4.elapsed().as_secs_f64());
    app_log!("[silero]   segments:        {}  (avg duration: {}ms)", segments.len(), seg_dur_avg);

    Ok((waveform, segments))
}

/// Compute waveform peaks from in-memory samples (no file I/O).
/// Uses stride-3 sampling (≈16kHz effective) for 3× faster processing.
fn compute_peaks_from_samples(samples: &[i16], rate: u32) -> WaveformData {
    let bucket = (rate as usize * 50) / 1000; // samples per 50ms bucket at full rate
    let stride = 3usize; // treat 48kHz as ~16kHz for peak computation
    let bucket_strided = (bucket / stride).max(1);

    let mut peaks: Vec<(f32, f32)> = Vec::new();
    let mut lo = f32::MAX;
    let mut hi = f32::MIN;
    let mut n = 0usize;
    let mut total = 0u64;

    for (i, &s) in samples.iter().enumerate() {
        total += 1;
        if i % stride != 0 { continue; }
        let v = s as f32 / 32768.0;
        if v < lo { lo = v; }
        if v > hi { hi = v; }
        n += 1;
        if n >= bucket_strided {
            peaks.push((
                if lo == f32::MAX { 0.0 } else { lo },
                if hi == f32::MIN { 0.0 } else { hi },
            ));
            lo = f32::MAX;
            hi = f32::MIN;
            n = 0;
        }
    }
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
        .max(0.001);

    WaveformData {
        peaks,
        duration_ms: if rate > 0 { total * 1000 / rate as u64 } else { 0 },
        max_peak,
    }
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
// Stage 2: RNNoise (nnnoiseless) — parallel
// ─────────────────────────────────────────────────────────────────────────────

/// Denoise 48 kHz i16 audio using `n_threads` parallel workers.
/// Each thread gets an equal slice and its own independent DenoiseState.
/// Small boundary artifacts are acceptable for VAD purposes.
fn rnnoise_denoise_parallel(samples: &[i16], n_threads: usize) -> Vec<f32> {
    use nnnoiseless::DenoiseState;
    const FRAME: usize = nnnoiseless::FRAME_SIZE; // 480 samples @ 48 kHz

    let n = samples.len();
    let n_threads = n_threads.max(1);

    // Align each chunk boundary to FRAME size
    let frames_total = (n + FRAME - 1) / FRAME;
    let frames_per_thread = (frames_total / n_threads).max(1);
    let samples_per_chunk = frames_per_thread * FRAME;

    let chunks: Vec<&[i16]> = samples.chunks(samples_per_chunk).collect();

    let results: Vec<Vec<f32>> = std::thread::scope(|scope| {
        let handles: Vec<_> = chunks
            .iter()
            .map(|&chunk| {
                scope.spawn(move || {
                    let mut out = vec![0.0f32; chunk.len()];
                    let mut state = Box::new(DenoiseState::new());
                    let mut in_buf = [0.0f32; FRAME];
                    let mut out_buf = [0.0f32; FRAME];

                    for (i, frame) in chunk.chunks(FRAME).enumerate() {
                        for (j, x) in in_buf.iter_mut().enumerate() {
                            *x = if j < frame.len() { frame[j] as f32 } else { 0.0 };
                        }
                        state.process_frame(&mut out_buf, &in_buf);
                        let base = i * FRAME;
                        let write_len = frame.len().min(FRAME);
                        for k in 0..write_len {
                            out[base + k] = out_buf[k] / 32_768.0;
                        }
                    }
                    out
                })
            })
            .collect();

        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    results.into_iter().flatten().collect()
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

/// PID of the ffmpeg extraction that is currently running (killed on app exit:
/// ffmpeg is a separate process and would otherwise keep writing a WAV of
/// hundreds of MB into /tmp after the app is gone).
static RUNNING_FFMPEG: std::sync::Mutex<Option<std::process::Child>> = std::sync::Mutex::new(None);

/// ffmpeg that wrote nothing for this long is stuck (dead network folder, broken file).
const FFMPEG_STALL: std::time::Duration = std::time::Duration::from_secs(60);
/// ffprobe reads only the beginning of the file.
const FFPROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Kill a running ffmpeg extraction (app shutdown).
pub fn kill_running_extraction() {
    let child = RUNNING_FFMPEG.lock().ok().and_then(|mut c| c.take());
    if let Some(child) = child {
        stop_child(child);
    }
}

/// Kills the process and waits for its end, but not forever: one that hangs in a read
/// from a dead network folder ends only when the read does. Never call it with
/// RUNNING_FFMPEG locked, the app takes that lock when it closes.
fn stop_child(mut child: std::process::Child) {
    let _ = child.kill();
    for _ in 0..50 {
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Extract mono 48kHz WAV from video into `out` using ffmpeg.
/// `audio_stream` selects which audio stream to extract (0-based); None = default stream.
/// `is_cancelled` is polled every 100 ms: when it returns true, ffmpeg is killed,
/// `out` is removed and an error is returned (a newer analysis/video replaced this one).
///
/// Surround tracks (5.1, 7.1 …) use only the centre channel, where films keep the
/// dialogue: a mono downmix buries it under music and effects from the other
/// channels (Antz: VAD heard speech in 10.7 % of the film, centre only 32.4 %;
/// the offset score went 382 → 967). The layout is checked first: on a stereo
/// track `pan=mono|c0=FC` does not fail, it silently produces silence.
pub fn extract_audio(
    video_path: &PathBuf,
    audio_stream: Option<usize>,
    out: &std::path::Path,
    is_cancelled: &dyn Fn() -> bool,
) -> anyhow::Result<()> {
    let layout = match audio_layout(video_path, audio_stream, FFPROBE_TIMEOUT, is_cancelled) {
        AudioLayout::NoAudio => anyhow::bail!("this video has no sound"),
        AudioLayout::Stuck => anyhow::bail!("the video file cannot be read"),
        AudioLayout::Unknown => None,
        AudioLayout::Known(layout) => Some(layout),
    };
    if is_cancelled() {
        anyhow::bail!("cancelled");
    }
    let centre = layout.as_deref().is_some_and(layout_has_centre);
    crate::app_log!(
        "[waveform] audio layout {}: {}",
        layout.as_deref().unwrap_or("unknown"),
        if centre { "centre channel" } else { "mono downmix" }
    );
    let mono: &[&str] = if centre { &["-af", "pan=mono|c0=FC"] } else { &["-ac", "1"] };
    run_ffmpeg_extract(video_path, audio_stream, out, is_cancelled, mono, FFMPEG_STALL)
}

#[derive(Debug, PartialEq)]
enum AudioLayout {
    /// "5.1(side)", "stereo" …
    Known(String),
    /// Not in the file, or ffprobe is missing.
    Unknown,
    NoAudio,
    /// No answer in time.
    Stuck,
}

/// Channel layout of the audio stream, from ffprobe (the GNOME runtime ships it next
/// to ffmpeg). `audio_stream` None = first audio stream.
fn audio_layout(
    video_path: &PathBuf,
    audio_stream: Option<usize>,
    timeout: std::time::Duration,
    is_cancelled: &dyn Fn() -> bool,
) -> AudioLayout {
    use std::io::Read;
    let child = crate::tools::command("ffprobe")
        .args(["-v", "error", "-select_streams"])
        .arg(format!("a:{}", audio_stream.unwrap_or(0)))
        // codec_type is always there, so an empty answer means no such stream
        .args(["-show_entries", "stream=codec_type,channel_layout", "-of", "csv=p=0"])
        .arg(video_path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return AudioLayout::Unknown };
    let end = std::time::Instant::now() + timeout;
    // The answer is one short line, it cannot fill the pipe
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if std::time::Instant::now() < end && !is_cancelled() => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Ok(None) => {
                stop_child(child);
                return AudioLayout::Stuck;
            }
            Err(_) => return AudioLayout::Unknown,
        }
    };
    let mut text = String::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_string(&mut text);
    }
    match text.lines().next().map(str::trim) {
        Some(line) if !line.is_empty() => match line.split_once(',') {
            Some((_, layout)) if !layout.is_empty() && layout != "unknown" => AudioLayout::Known(layout.to_string()),
            _ => AudioLayout::Unknown,
        },
        _ if status.success() => AudioLayout::NoAudio,
        _ => AudioLayout::Unknown,
    }
}

/// Layouts with a front-centre channel (`ffmpeg -layouts`).
fn layout_has_centre(layout: &str) -> bool {
    const NO_CENTRE: &[&str] = &[
        "stereo", "2.1", "quad", "quad(side)", "3.0(back)", "6.0(front)", "6.1(front)",
        "downmix", "binaural", "cube",
    ];
    let known_centre = layout.starts_with(|c: char| c.is_ascii_digit())
        || matches!(layout, "mono" | "hexagonal" | "octagonal" | "hexadecagonal");
    known_centre && !NO_CENTRE.contains(&layout) && !layout.contains("channels")
}

/// No room for the WAV (about 350 MB per hour of video) in this folder
#[derive(Debug)]
struct DiskFull(PathBuf);

impl std::fmt::Display for DiskFull {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "not enough free space in {}", self.0.display())
    }
}

impl std::error::Error for DiskFull {}

/// ffmpeg exits with the low byte of `-errno`: ENOSPC (28) → 228, and EDQUOT (122) → 134.
/// The second one is the limit that systemd sets on /tmp for every user; `df` does not show it.
fn disk_was_full(exit_code: i32) -> bool {
    matches!(exit_code & 0xff, 228 | 134)
}

fn run_ffmpeg_extract(
    video_path: &PathBuf,
    audio_stream: Option<usize>,
    out: &std::path::Path,
    is_cancelled: &dyn Fn() -> bool,
    mono_args: &[&str],
    stall: std::time::Duration,
) -> anyhow::Result<()> {
    let mut args = vec![
        "-y".to_string(),
        "-i".to_string(),
        video_path.to_str().unwrap_or("").to_string(),
        "-vn".to_string(),
    ];
    if let Some(n) = audio_stream {
        args.push("-map".to_string());
        args.push(format!("a:{}", n));
    }
    args.extend(mono_args.iter().map(|a| a.to_string()));
    args.extend([
        "-ar".to_string(),
        "48000".to_string(),
        "-acodec".to_string(),
        "pcm_s16le".to_string(),
        out.to_string_lossy().to_string(),
    ]);
    let child = crate::tools::command("ffmpeg")
        .args(&args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    let pid = child.id();
    // The child lives in RUNNING_FFMPEG so kill_running_extraction() can reach it;
    // None there = it was killed on app exit.
    // An older extraction that did not notice yet that it was cancelled ends here.
    let older = RUNNING_FFMPEG.lock().unwrap().replace(child);
    if let Some(older) = older {
        stop_child(older);
    }
    let mut written = 0;
    let mut last_write = std::time::Instant::now();
    let result = loop {
        let given_up = {
            let mut running = RUNNING_FFMPEG.lock().unwrap();
            let Some(child) = running.as_mut().filter(|c| c.id() == pid) else {
                break Err(anyhow::anyhow!("cancelled"));
            };
            match child.try_wait() {
                Ok(Some(status)) => {
                    *running = None;
                    break Ok(status);
                }
                Ok(None) => {}
                Err(e) => {
                    *running = None;
                    break Err(anyhow::anyhow!("waiting for ffmpeg failed: {e}"));
                }
            }
            let size = std::fs::metadata(out).map_or(0, |m| m.len());
            if size != written {
                written = size;
                last_write = std::time::Instant::now();
            }
            let reason = if is_cancelled() {
                Some("cancelled")
            } else if last_write.elapsed() > stall {
                Some("reading the sound got stuck")
            } else {
                None
            };
            reason.map(|r| (r, running.take()))
        };
        if let Some((reason, child)) = given_up {
            if let Some(child) = child {
                stop_child(child);
            }
            let _ = std::fs::remove_file(out);
            break Err(anyhow::anyhow!(reason));
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    let status = result?;
    if !status.success() {
        let _ = std::fs::remove_file(out);
        if status.code().is_some_and(disk_was_full) {
            return Err(DiskFull(out.parent().unwrap_or(out).to_path_buf()).into());
        }
        anyhow::bail!("ffmpeg exited with status {}", status);
    }
    Ok(())
}


/// Izvlači VAD segmente iz videa i čuva ih kao JSON (`[[start_ms, end_ms, confidence], ...]`),
/// da bi se auto-sync algoritmi mogli proveravati bez aplikacije (`autosync::real_file`):
/// `GSUB_VIDEO=/put/video.mkv GSUB_VAD_OUT=/put/vad.json cargo test dump_vad -- --ignored --nocapture`
#[cfg(test)]
mod vad_dump {
    #[test]
    #[ignore]
    fn dump_vad() {
        let video = std::path::PathBuf::from(std::env::var("GSUB_VIDEO").expect("GSUB_VIDEO"));
        let out = std::env::var("GSUB_VAD_OUT").expect("GSUB_VAD_OUT");
        let wav = std::path::PathBuf::from(format!("{out}.wav"));
        // GSUB_AUDIO_STREAM=N (default 0); GSUB_VAD_MONO=1 = old mono downmix, for comparison
        let stream = std::env::var("GSUB_AUDIO_STREAM").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
        if std::env::var("GSUB_VAD_MONO").is_ok() {
            super::run_ffmpeg_extract(&video, Some(stream), &wav, &|| false, &["-ac", "1"], super::FFMPEG_STALL).unwrap();
        } else {
            super::extract_audio(&video, Some(stream), &wav, &|| false).unwrap();
        }
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        let rnnoise = std::env::var("GSUB_VAD_NO_RNNOISE").is_err();
        let (_, vad) = super::analyze(&wav, rnnoise, threads, &|| true, &|_| {}).unwrap();
        let _ = std::fs::remove_file(&wav);
        let rows: Vec<(u64, u64, f32)> = vad.iter().map(|s| (s.start_ms, s.end_ms, s.confidence)).collect();
        std::fs::write(&out, serde_json::to_string(&rows).unwrap()).unwrap();
        println!("{} segments → {out}", rows.len());
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    fn full_disk_exit_codes() {
        for code in [256 - 28, 256 - 122, -28] {
            assert!(super::disk_was_full(code), "{code}");
        }
        for code in [1, 255, 254] {
            assert!(!super::disk_was_full(code), "{code}");
        }
    }

    /// A pipe nobody writes to behaves like a file on a dead network folder.
    #[test]
    #[cfg(unix)]
    fn stuck_file_does_not_hang() {
        let have = |bin| std::process::Command::new(bin).arg("-version").output().is_ok();
        if !have("ffmpeg") || !have("ffprobe") {
            return;
        }
        let dir = std::env::temp_dir().join(format!("gsubtitler-stuck-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pipe = dir.join("video.mkv");
        assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
        let second = std::time::Duration::from_secs(1);
        let t = std::time::Instant::now();
        assert_eq!(audio_layout(&pipe, Some(0), second, &|| false), AudioLayout::Stuck);
        let e = run_ffmpeg_extract(&pipe, Some(0), &dir.join("a.wav"), &|| false, &["-ac", "1"], second).unwrap_err();
        assert!(e.to_string().contains("stuck"), "{e}");
        assert!(t.elapsed().as_secs() < 10, "{:?}", t.elapsed());
        assert!(RUNNING_FFMPEG.lock().unwrap().is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The whole analysis when the temporary folder is too small:
    /// `TMPDIR=/small/tmpfs GSUB_VIDEO=/path/video.mkv cargo test full_temp_dir -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn full_temp_dir() {
        let video = std::path::PathBuf::from(std::env::var("GSUB_VIDEO").unwrap());
        let (data, _) = super::run_analysis(&video, 0, 1, &|| true).unwrap();
        println!("{} ms", data.duration_ms);
    }

    #[test]
    fn centre_only_for_layouts_with_fc() {
        for l in ["5.1", "5.1(side)", "7.1", "7.1(wide)", "5.1.4", "3.0", "4.0", "6.1", "mono", "hexagonal"] {
            assert!(layout_has_centre(l), "{l}");
        }
        for l in ["stereo", "2.1", "quad", "3.0(back)", "6.1(front)", "6 channels", "downmix"] {
            assert!(!layout_has_centre(l), "{l}");
        }
    }
}

/// Temp WAV of one analysis: unique per analysis and app instance, so two
/// extractions never share a file.
fn analysis_wav_path(dir: &std::path::Path, generation: u64) -> PathBuf {
    dir.join(format!("gsubtitler_waveform_{}_{}.wav", std::process::id(), generation))
}

/// Where the WAV goes when the temporary folder is full: on Linux /tmp is in memory and has a
/// limit per user, the cache folder is on the disk.
fn spare_wav_dir() -> Option<PathBuf> {
    if cfg!(windows) { None } else { dirs::cache_dir().map(|d| d.join("gsubtitler")) }
}

/// Remove this instance's leftover analysis WAVs (normally each analysis deletes its
/// own; leftovers only if the app is closed mid-analysis), plus the old fixed name.
pub fn cleanup_analysis_wavs() {
    let tmp = std::env::temp_dir();
    let prefix = format!("gsubtitler_waveform_{}_", std::process::id());
    for dir in std::iter::once(tmp.clone()).chain(spare_wav_dir()) {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(&prefix) && name.ends_with(".wav") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    let _ = std::fs::remove_file(tmp.join("gsubtitler_waveform.wav"));
}

/// Whole analysis (blocking, for a background thread): ffmpeg → WAV → peaks + VAD,
/// threads and RNNoise from settings. `is_current` false = a newer analysis or a
/// reset took over (ffmpeg is killed, the result is an error "cancelled").
pub fn run_analysis(
    video_path: &PathBuf,
    audio_stream: usize,
    generation: u64,
    is_current: &dyn Fn() -> bool,
) -> anyhow::Result<(WaveformData, Vec<VadSegment>)> {
    run_analysis_with(video_path, audio_stream, generation, is_current, &|_| {})
}

/// `run_analysis` that also reports its steps (from the calling thread).
pub fn run_analysis_with(
    video_path: &PathBuf,
    audio_stream: usize,
    generation: u64,
    is_current: &dyn Fn() -> bool,
    on_step: &dyn Fn(Step),
) -> anyhow::Result<(WaveformData, Vec<VadSegment>)> {
    let mut wav = analysis_wav_path(&std::env::temp_dir(), generation);
    let result = (|| {
        let n_threads = crate::settings::effective_threads();
        let use_rnnoise = crate::settings::SETTINGS.lock().unwrap().use_rnnoise;
        app_log!("[timing] Starting analysis #{}: threads={}, rnnoise={}", generation, n_threads, use_rnnoise);
        let t0 = std::time::Instant::now();
        if let Err(e) = extract_audio(video_path, Some(audio_stream), &wav, &|| !is_current()) {
            let spare = spare_wav_dir().filter(|dir| e.is::<DiskFull>() && std::fs::create_dir_all(dir).is_ok());
            let Some(dir) = spare else { return Err(e) };
            app_log!("[waveform] {e}, using {}", dir.display());
            wav = analysis_wav_path(&dir, generation);
            extract_audio(video_path, Some(audio_stream), &wav, &|| !is_current())?;
        }
        app_log!("[timing] ffmpeg extract:  {:.2}s", t0.elapsed().as_secs_f64());
        if !is_current() {
            anyhow::bail!("cancelled");
        }
        let t1 = std::time::Instant::now();
        let out = analyze(&wav, use_rnnoise, n_threads, is_current, on_step)?;
        app_log!("[timing] analyze total:   {:.2}s", t1.elapsed().as_secs_f64());
        app_log!("[timing] TOTAL:            {:.2}s", t0.elapsed().as_secs_f64());
        Ok(out)
    })();
    // The WAV is only needed during analysis (read once)
    let _ = std::fs::remove_file(&wav);
    result
}

/// VAD alignment score per subtitle start: distance to the nearest speech start.
/// 1 = good (< 250 ms), 2 = partial (< 600 ms), 3 = miss (< 1.5 s), 4 = no speech near.
pub fn alignment_scores(starts: impl Iterator<Item = u64>, vad: &[VadSegment]) -> Vec<u8> {
    starts
        .map(|start| {
            let d = vad
                .iter()
                .map(|seg| (seg.start_ms as f64 - start as f64).abs())
                .fold(f64::MAX, f64::min);
            if d < 250.0 {
                1
            } else if d < 600.0 {
                2
            } else if d < 1500.0 {
                3
            } else {
                4
            }
        })
        .collect()
}
