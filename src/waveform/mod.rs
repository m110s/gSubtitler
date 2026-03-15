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
