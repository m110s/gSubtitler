// Utility functions for gSubtitler

use std::path::Path;

/// Detect the encoding of a subtitle file
pub fn detect_encoding(data: &[u8]) -> Option<&'static str> {
    // Try UTF-8 first
    if std::str::from_utf8(data).is_ok() {
        return Some("UTF-8");
    }

    // Try Windows-1250 (Central European)
    if let Ok(_) = encoding_rs::WINDOWS_1250.decode(data) {
        return Some("WINDOWS-1250");
    }

    // Try Windows-1251 (Cyrillic)
    if let Ok(_) = encoding_rs::WINDOWS_1251.decode(data) {
        return Some("WINDOWS-1251");
    }

    // Try ISO-8859-1
    if let Ok(_) = encoding_rs::ISO_8859_2.decode(data) {
        return Some("ISO-8859-2");
    }

    None
}

/// Convert bytes to string with specified encoding
pub fn decode_bytes(data: &[u8], encoding: &str) -> Option<String> {
    let encoding = match encoding {
        "UTF-8" => encoding_rs::UTF_8,
        "WINDOWS-1250" | "CP1250" => encoding_rs::WINDOWS_1250,
        "WINDOWS-1251" | "CP1251" => encoding_rs::WINDOWS_1251,
        "ISO-8859-1" | "LATIN1" => encoding_rs::ISO_8859_2,
        "ISO-8859-2" | "LATIN2" => encoding_rs::ISO_8859_2,
        _ => encoding_rs::UTF_8,
    };

    encoding.decode(data).0.into_owned().into()
}

/// Format milliseconds as SRT time format (HH:MM:SS,mmm)
pub fn format_srt_time(ms: u64) -> String {
    let hours = ms / 3_600_000;
    let minutes = (ms % 3_600_000) / 60_000;
    let seconds = (ms % 60_000) / 1_000;
    let millis = ms % 1_000;

    format!("{:02}:{:02}:{:02},{:03}", hours, minutes, seconds, millis)
}

/// Parse SRT time format to milliseconds
pub fn parse_srt_time(time_str: &str) -> Option<u64> {
    let parts: Vec<&str> = time_str.split(&[':', ',']).collect();
    if parts.len() != 4 {
        return None;
    }

    let hours: u64 = parts[0].parse().ok()?;
    let minutes: u64 = parts[1].parse().ok()?;
    let seconds: u64 = parts[2].parse().ok()?;
    let millis: u64 = parts[3].parse().ok()?;

    Some(hours * 3_600_000 + minutes * 60_000 + seconds * 1_000 + millis)
}

/// Get the base name of a video file (without extension)
pub fn get_video_base_name(path: &Path) -> Option<String> {
    path.file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.to_string())
}

/// Check if a file is a subtitle file based on extension
pub fn is_subtitle_file(path: &Path) -> bool {
    if let Some(ext) = path.extension() {
        if let Some(ext_str) = ext.to_str() {
            return matches!(
                ext_str.to_lowercase().as_str(),
                "srt" | "sub" | "ass" | "ssa" | "vtt"
            );
        }
    }
    false
}

/// Get video file extensions
pub fn video_extensions() -> Vec<&'static str> {
    vec![
        "mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v", "mpg", "mpeg", "ts", "m2ts",
    ]
}
