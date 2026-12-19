//! Subtitle file I/O without UI: read + detect encoding + line ending + parse,
//! serialize for Save / the temp file mpv reads during sync, matching video and
//! subtitle files (same name, other extension).

use crate::utils::{self, SubtitleEntry};
use std::path::{Path, PathBuf};

/// A subtitle file as loaded.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub entries: Vec<SubtitleEntry>,
    /// Catalog ID (`utf-8`, `cp1250`, …)
    pub encoding: String,
    /// "LF", "CRLF" or "CR"
    pub line_ending: String,
    /// How the encoding was chosen (tooltip of the encoding combo).
    pub encoding_tooltip: String,
}

/// Read and parse `path`; `forced_encoding` skips detection (encoding combo).
pub fn load(path: &Path, forced_encoding: Option<&str>) -> Result<Loaded, String> {
    let data = std::fs::read(path).map_err(|e| format!("Failed to read subtitle file: {}", e))?;
    let detection = match forced_encoding {
        Some(enc) => utils::EncodingDetectionResult::forced(enc),
        None => utils::detect_subtitle_encoding_with_preferences(&data),
    };
    let encoding = detection.encoding.clone();
    let content = utils::decode_bytes(&data, &encoding).ok_or_else(|| "Failed to decode subtitle file".to_string())?;
    // Old Mac "CR" files: normalize so .lines() splits them
    let (content, line_ending) = if content.contains("\r\n") {
        (content, "CRLF")
    } else if content.contains('\r') && !content.contains('\n') {
        (content.replace('\r', "\n"), "CR")
    } else {
        (content, "LF")
    };
    let ext = path.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase());
    let entries = match ext.as_deref() {
        Some("sub") => utils::parse_sub(&content),
        Some("vtt") => utils::parse_vtt(&content),
        Some("ass") | Some("ssa") => utils::parse_ass(&content),
        _ => utils::parse_srt(&content),
    };
    Ok(Loaded {
        entries,
        encoding,
        line_ending: line_ending.to_string(),
        encoding_tooltip: detection.tooltip_text(),
    })
}

/// Bytes of `entries` in `format` (srt/vtt/ass/ssa/sub) with the given encoding and
/// line ending; `fps` only matters for MicroDVD.
pub fn serialize(entries: &[SubtitleEntry], format: &str, encoding: &str, line_ending: &str, fps: f64) -> Vec<u8> {
    let content = utils::serialize_subtitles(entries, format, fps);
    let content = utils::apply_line_ending(&content, line_ending);
    utils::encode_string(&content, encoding)
}

/// Format for Ctrl+S: only SRT files are written in place (the parser drops ASS
/// styles and VTT cue settings, so overwriting those would lose data).
pub fn is_srt(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("srt"))
}

/// `.{stem}.tmp.srt` next to the subtitle: what mpv shows while syncing (the original
/// is untouched until Save).
pub fn temp_path(subtitle: &Path) -> PathBuf {
    let stem = subtitle.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    subtitle.with_file_name(format!(".{}.tmp.srt", stem))
}

pub const SUBTITLE_EXTENSIONS: [&str; 5] = ["srt", "sub", "ass", "ssa", "vtt"];
pub const MATCH_VIDEO_EXTENSIONS: [&str; 5] = ["mkv", "mp4", "avi", "mov", "webm"];

/// Subtitle with the video's name (srt, sub, ass, ssa, vtt).
pub fn find_matching_subtitle(video: &Path) -> Option<PathBuf> {
    find_sibling(video, &SUBTITLE_EXTENSIONS)
}

/// Video with the subtitle's name (mkv, mp4, avi, mov, webm).
pub fn find_matching_video(subtitle: &Path) -> Option<PathBuf> {
    find_sibling(subtitle, &MATCH_VIDEO_EXTENSIONS)
}

fn find_sibling(path: &Path, exts: &[&str]) -> Option<PathBuf> {
    let stem = path.file_stem()?.to_string_lossy().to_string();
    let parent = path.parent()?;
    exts.iter().map(|ext| parent.join(format!("{}.{}", stem, ext))).find(|p| p.exists())
}

/// "1,024 subtitles" footer helpers: total length as "1h 05m" / "42m".
pub fn total_duration_label(entries: &[SubtitleEntry]) -> String {
    let end_ms = entries.iter().map(|e| e.end_ms).max().unwrap_or(0);
    let total_min = end_ms / 60_000;
    let (h, m) = (total_min / 60, total_min % 60);
    if h > 0 { format!("{}h {:02}m", h, m) } else { format!("{}m", m) }
}

/// "LF (Lin)" / "CRLF (Win)" / "CR (Mac)".
pub fn line_ending_label(le: &str) -> &'static str {
    match le {
        "CRLF" => "CRLF (Win)",
        "CR" => "CR (Mac)",
        _ => "LF (Lin)",
    }
}
