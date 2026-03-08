// Utility functions for gSubtitler

use std::path::Path;

/// A single subtitle entry
#[derive(Debug, Clone)]
pub struct SubtitleEntry {
    pub index: u32,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

/// Parse an SRT file content into subtitle entries
pub fn parse_srt(content: &str) -> Vec<SubtitleEntry> {
    let mut entries = Vec::new();
    let mut lines = content.lines().peekable();

    while lines.peek().is_some() {
        // Skip empty lines
        while let Some(line) = lines.peek() {
            if line.trim().is_empty() {
                lines.next();
            } else {
                break;
            }
        }

        // Parse index
        let index_line = match lines.next() {
            Some(l) => l.trim(),
            None => break,
        };
        let index: u32 = match index_line.parse() {
            Ok(i) => i,
            Err(_) => continue,
        };

        // Parse time line
        let time_line = match lines.next() {
            Some(l) => l.trim(),
            None => break,
        };
        let time_parts: Vec<&str> = time_line.split(" --> ").collect();
        if time_parts.len() != 2 {
            continue;
        }
        let start_ms = match parse_srt_time(time_parts[0].trim()) {
            Some(t) => t,
            None => continue,
        };
        let end_ms = match parse_srt_time(time_parts[1].trim()) {
            Some(t) => t,
            None => continue,
        };

        // Collect text lines until empty line or EOF
        let mut text_lines = Vec::new();
        while let Some(line) = lines.peek() {
            if line.trim().is_empty() {
                break;
            }
            text_lines.push(lines.next().unwrap().to_string());
        }

        entries.push(SubtitleEntry {
            index,
            start_ms,
            end_ms,
            text: text_lines.join("\n"),
        });
    }

    entries
}

/// Detect the encoding of a subtitle file
pub fn detect_encoding(data: &[u8]) -> Option<&'static str> {
    // Try UTF-8 first
    if std::str::from_utf8(data).is_ok() {
        return Some("UTF-8");
    }

    // Try Windows-1250 (Central European)
    let (_, _, had_errors) = encoding_rs::WINDOWS_1250.decode(data);
    if !had_errors {
        return Some("WINDOWS-1250");
    }

    // Try Windows-1251 (Cyrillic)
    let (_, _, had_errors) = encoding_rs::WINDOWS_1251.decode(data);
    if !had_errors {
        return Some("WINDOWS-1251");
    }

    // Try ISO-8859-2
    let (_, _, had_errors) = encoding_rs::ISO_8859_2.decode(data);
    if !had_errors {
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

/// Encode a string to bytes using the specified encoding
pub fn encode_string(text: &str, encoding_name: &str) -> Vec<u8> {
    let enc = match encoding_name {
        "WINDOWS-1250" | "CP1250" => encoding_rs::WINDOWS_1250,
        "WINDOWS-1251" | "CP1251" => encoding_rs::WINDOWS_1251,
        "ISO-8859-1" | "LATIN1" => encoding_rs::ISO_8859_2,
        "ISO-8859-2" | "LATIN2" => encoding_rs::ISO_8859_2,
        _ => return text.as_bytes().to_vec(), // UTF-8 passthrough
    };

    let (bytes, _, _) = enc.encode(text);
    bytes.into_owned()
}

/// Format milliseconds as SRT time format (HH:MM:SS,mmm)
pub fn format_srt_time(ms: u64) -> String {
    let hours = ms / 3_600_000;
    let minutes = (ms % 3_600_000) / 60_000;
    let seconds = (ms % 60_000) / 1_000;
    let millis = ms % 1_000;

    format!("{:02}:{:02}:{:02},{:03}", hours, minutes, seconds, millis)
}

/// Format duration in milliseconds as a short readable string (e.g. "2.541s", "1:05.200")
pub fn format_duration_short(ms: u64) -> String {
    let seconds = ms / 1_000;
    let millis = ms % 1_000;
    if seconds < 60 {
        format!("{}.{:03}s", seconds, millis)
    } else {
        let minutes = seconds / 60;
        let secs = seconds % 60;
        format!("{}:{:02}.{:03}", minutes, secs, millis)
    }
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

/// Strip HTML/XML tags from subtitle text (e.g. <font>, <b>, <i>)
pub fn strip_html_tags(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut in_tag = false;
    for ch in text.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => result.push(ch),
            _ => {}
        }
    }
    result
}

/// A sync reference point: maps original subtitle time to target video time
#[derive(Debug, Clone)]
pub struct SyncPoint {
    pub subtitle_index: usize,
    pub original_ms: u64,
    pub target_ms: u64,
}

/// Apply piecewise linear sync to subtitle entries using N sync points (minimum 2).
/// Points are sorted by original_ms. Segments:
/// - Before first point: pure shift (same offset as first point)
/// - Between points[i] and points[i+1]: linear interpolation
/// - After last point: pure shift (same offset as last point)
pub fn apply_piecewise_sync(entries: &mut Vec<SubtitleEntry>, points: &[SyncPoint]) {
    if points.len() < 2 {
        return;
    }

    let mut sorted = points.to_vec();
    sorted.sort_by_key(|p| p.original_ms);

    for entry in entries.iter_mut() {
        entry.start_ms = remap_time(entry.start_ms, &sorted);
        entry.end_ms = remap_time(entry.end_ms, &sorted);
    }
}

fn remap_time(original: u64, points: &[SyncPoint]) -> u64 {
    let first = &points[0];
    let last = &points[points.len() - 1];

    // Before first point: pure shift
    if original <= first.original_ms {
        let offset = first.target_ms as i64 - first.original_ms as i64;
        return (original as i64 + offset).max(0) as u64;
    }

    // After last point: pure shift
    if original >= last.original_ms {
        let offset = last.target_ms as i64 - last.original_ms as i64;
        return (original as i64 + offset).max(0) as u64;
    }

    // Find segment
    for i in 0..points.len() - 1 {
        let a = &points[i];
        let b = &points[i + 1];
        if original >= a.original_ms && original <= b.original_ms {
            let range_orig = b.original_ms as f64 - a.original_ms as f64;
            if range_orig < 1.0 {
                return a.target_ms;
            }
            let range_target = b.target_ms as f64 - a.target_ms as f64;
            let t = (original as f64 - a.original_ms as f64) / range_orig;
            let result = a.target_ms as f64 + t * range_target;
            return result.max(0.0) as u64;
        }
    }

    original
}

/// Serialize subtitle entries back to SRT format
pub fn serialize_srt(entries: &[SubtitleEntry]) -> String {
    let mut output = String::new();
    for (i, entry) in entries.iter().enumerate() {
        if i > 0 {
            output.push('\n');
        }
        output.push_str(&format!("{}\n", i + 1));
        output.push_str(&format!(
            "{} --> {}\n",
            format_srt_time(entry.start_ms),
            format_srt_time(entry.end_ms)
        ));
        output.push_str(&entry.text);
        output.push('\n');
    }
    output
}

/// Get video file extensions
pub fn video_extensions() -> Vec<&'static str> {
    vec![
        "mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v", "mpg", "mpeg", "ts", "m2ts",
    ]
}

/// Check if a file is a video file based on extension
pub fn is_video_file(path: &Path) -> bool {
    if let Some(ext) = path.extension() {
        if let Some(ext_str) = ext.to_str() {
            return video_extensions().contains(&ext_str.to_lowercase().as_str());
        }
    }
    false
}
