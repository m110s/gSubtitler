//! Finished audio analyses on the disk, so that a video that was open before (the last
//! episode, a renamed file) is ready at once.
//!
//! One small file per video content + audio track + settings, in the app's cache folder:
//! `GSA1`, length, highest peak, peaks (i16 pairs), speech segments. Little endian.

use std::path::{Path, PathBuf};

use crate::waveform::{VadSegment, WaveformData};

const MAGIC: &[u8; 4] = b"GSA1";
/// The oldest ones are deleted above this (a film takes about 0.6 MB).
const MAX_FILES: usize = 100;

/// Same key = same analysis. `None` when the video cannot be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key(String);

impl Key {
    /// From the content (size + first and last 64 kB), not from the path: renaming or
    /// moving the video keeps it.
    pub fn new(video: &Path, audio_stream: usize, use_rnnoise: bool) -> Option<Self> {
        let hash = crate::opensubtitles::compute_hash(video.to_str()?).ok()?;
        Some(Self(format!("{hash}-{audio_stream}{}", if use_rnnoise { "-rnnoise" } else { "" })))
    }
}

fn folder() -> Option<PathBuf> {
    dirs::cache_dir().map(|d| d.join("gsubtitler").join("analysis"))
}

pub fn load(key: &Key) -> Option<(WaveformData, Vec<VadSegment>)> {
    load_from(&folder()?, key)
}

pub fn store(key: &Key, waveform: &WaveformData, speech: &[VadSegment]) {
    if let Some(dir) = folder() {
        if let Err(e) = store_in(&dir, key, waveform, speech, MAX_FILES) {
            app_log!("[analysis cache] not saved: {e}");
        }
    }
}

fn load_from(dir: &Path, key: &Key) -> Option<(WaveformData, Vec<VadSegment>)> {
    let path = dir.join(&key.0);
    let found = decode(&std::fs::read(&path).ok()?);
    match found {
        // Used now: the last one to be deleted
        Some(_) => {
            let _ = std::fs::File::options()
                .append(true)
                .open(&path)
                .and_then(|f| f.set_modified(std::time::SystemTime::now()));
        }
        None => app_log!("[analysis cache] {} is damaged, analyzing again", path.display()),
    }
    found
}

fn store_in(dir: &Path, key: &Key, waveform: &WaveformData, speech: &[VadSegment], max: usize) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    crate::utils::write_atomic(&dir.join(&key.0), &encode(waveform, speech))?;
    let mut files: Vec<_> = std::fs::read_dir(dir)?
        .flatten()
        .filter_map(|e| Some((e.metadata().ok().filter(|m| m.is_file())?.modified().ok()?, e.path())))
        .collect();
    files.sort();
    for (_, path) in files.iter().take(files.len().saturating_sub(max)) {
        let _ = std::fs::remove_file(path);
    }
    Ok(())
}

fn encode(waveform: &WaveformData, speech: &[VadSegment]) -> Vec<u8> {
    let mut out = Vec::with_capacity(24 + waveform.peaks.len() * 4 + speech.len() * 20);
    out.extend_from_slice(MAGIC);
    out.extend(waveform.duration_ms.to_le_bytes());
    out.extend(waveform.max_peak.to_le_bytes());
    out.extend((waveform.peaks.len() as u32).to_le_bytes());
    out.extend((speech.len() as u32).to_le_bytes());
    // The peaks come from 16-bit samples, so nothing is lost
    let sample = |v: f32| (v * 32768.0).round().clamp(-32768.0, 32767.0) as i16;
    for &(lo, hi) in &waveform.peaks {
        out.extend(sample(lo).to_le_bytes());
        out.extend(sample(hi).to_le_bytes());
    }
    for s in speech {
        out.extend(s.start_ms.to_le_bytes());
        out.extend(s.end_ms.to_le_bytes());
        out.extend(s.confidence.to_le_bytes());
    }
    out
}

fn decode(bytes: &[u8]) -> Option<(WaveformData, Vec<VadSegment>)> {
    let head = bytes.get(..24)?;
    let u32_at = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let u64_at = |b: &[u8], i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
    let (n_peaks, n_speech) = (u32_at(head, 16) as usize, u32_at(head, 20) as usize);
    if &head[..4] != MAGIC || bytes.len() != 24 + n_peaks * 4 + n_speech * 20 {
        return None;
    }
    let (peaks, speech) = bytes[24..].split_at(n_peaks * 4);
    let value = |b: &[u8]| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0;
    Some((
        WaveformData {
            peaks: peaks.chunks_exact(4).map(|c| (value(c), value(&c[2..]))).collect(),
            duration_ms: u64_at(head, 4),
            max_peak: f32::from_le_bytes(head[12..16].try_into().unwrap()),
        },
        speech
            .chunks_exact(20)
            .map(|c| VadSegment {
                start_ms: u64_at(c, 0),
                end_ms: u64_at(c, 8),
                confidence: f32::from_le_bytes(c[16..20].try_into().unwrap()),
            })
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("gsub-cache-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn sample() -> (WaveformData, Vec<VadSegment>) {
        (
            WaveformData { peaks: vec![(-1.0, 0.5), (-0.25, 32767.0 / 32768.0)], duration_ms: 100, max_peak: 1.0 },
            vec![VadSegment { start_ms: 10, end_ms: 90, confidence: 0.7 }],
        )
    }

    #[test]
    fn comes_back_the_same_and_damaged_files_are_ignored() {
        let d = dir("same");
        let key = Key("a".into());
        assert!(load_from(&d, &key).is_none());
        let (w, s) = sample();
        store_in(&d, &key, &w, &s, 10).unwrap();
        let (w2, s2) = load_from(&d, &key).unwrap();
        assert_eq!((w2.peaks, w2.duration_ms, w2.max_peak), (w.peaks.clone(), 100, 1.0));
        assert_eq!((s2.len(), s2[0].start_ms, s2[0].end_ms, s2[0].confidence), (1, 10, 90, 0.7));

        let bytes = std::fs::read(d.join("a")).unwrap();
        for bad in [&bytes[..bytes.len() - 1], &bytes[..10], b"", b"GSA0"] {
            std::fs::write(d.join("a"), bad).unwrap();
            assert!(load_from(&d, &key).is_none());
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn the_oldest_are_deleted_but_not_the_ones_in_use() {
        let d = dir("old");
        let (w, s) = sample();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(1000);
        for (i, name) in ["a", "b", "c"].iter().enumerate() {
            store_in(&d, &Key(name.to_string()), &w, &s, 3).unwrap();
            let f = std::fs::File::options().append(true).open(d.join(name)).unwrap();
            f.set_modified(old + std::time::Duration::from_secs(i as u64)).unwrap();
        }
        assert!(load_from(&d, &Key("a".into())).is_some());
        store_in(&d, &Key("d".into()), &w, &s, 3).unwrap();
        let has = |n: &str| d.join(n).exists();
        assert!(has("a") && !has("b") && has("c") && has("d"));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn key_follows_the_content_not_the_name() {
        let d = dir("key");
        let (a, b) = (d.join("a.mkv"), d.join("b.mkv"));
        std::fs::write(&a, vec![7u8; 200_000]).unwrap();
        let key = Key::new(&a, 0, false).unwrap();
        std::fs::rename(&a, &b).unwrap();
        assert_eq!(Key::new(&b, 0, false).unwrap(), key);
        assert_ne!(Key::new(&b, 1, false).unwrap(), key);
        assert_ne!(Key::new(&b, 0, true).unwrap(), key);
        std::fs::write(&b, vec![7u8; 200_001]).unwrap();
        assert_ne!(Key::new(&b, 0, false).unwrap(), key);
        assert!(Key::new(&a, 0, false).is_none());
        std::fs::remove_dir_all(d).unwrap();
    }
}
