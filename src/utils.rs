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

/// Parse an SRT file content into subtitle entries.
///
/// Tolerant: a cue starts at any line containing a valid `start --> end` timing
/// (dot or comma before milliseconds, arrow with or without spaces, coordinates
/// after the end time ignored). The index line is optional, and a missing blank
/// line between cues is handled (a number line directly followed by a timing line
/// starts the next cue).
pub fn parse_srt(content: &str) -> Vec<SubtitleEntry> {
    let lines: Vec<&str> = content.lines().collect();
    let mut entries = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        let Some((start_ms, end_ms)) = parse_srt_timing_line(lines[i]) else {
            i += 1;
            continue;
        };
        let index = i
            .checked_sub(1)
            .and_then(|p| lines[p].trim().parse::<u32>().ok())
            .unwrap_or(entries.len() as u32 + 1);
        i += 1;

        // Collect text lines until blank line, EOF or the start of the next cue
        let mut text_lines = Vec::new();
        while i < lines.len() {
            let line = lines[i];
            if line.trim().is_empty() || parse_srt_timing_line(line).is_some() {
                break;
            }
            let next_is_timing = lines
                .get(i + 1)
                .is_some_and(|n| parse_srt_timing_line(n).is_some());
            if next_is_timing && line.trim().parse::<u32>().is_ok() {
                break;
            }
            text_lines.push(line.to_string());
            i += 1;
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

/// Parse an SRT timing line: `00:00:01,000 --> 00:00:02,500 [X1:… coordinates]`.
fn parse_srt_timing_line(line: &str) -> Option<(u64, u64)> {
    let (start, end) = line.split_once("-->")?;
    let start_ms = parse_srt_time(start.trim())?;
    let end_ms = parse_srt_time(end.split_whitespace().next()?)?;
    Some((start_ms, end_ms))
}

/// Parse a MicroDVD (.sub) file content into subtitle entries.
/// Times are frame-based; FPS hint on first line `{1}{1}fps` is used if present, else 25.0.
pub fn parse_sub(content: &str) -> Vec<SubtitleEntry> {
    let mut entries = Vec::new();
    let mut fps = 25.0_f64;
    let mut index = 1u32;

    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // Expect {start}{end}text
        if !line.starts_with('{') {
            continue;
        }
        let close1 = match line.find('}') {
            Some(i) => i,
            None => continue,
        };
        let start_frame_str = &line[1..close1];
        let rest = &line[close1 + 1..];
        if !rest.starts_with('{') {
            continue;
        }
        let close2 = match rest.find('}') {
            Some(i) => i,
            None => continue,
        };
        let end_frame_str = &rest[1..close2];
        let text_raw = &rest[close2 + 1..];

        let start_frame: u64 = match start_frame_str.parse() {
            Ok(v) => v,
            Err(_) => continue,
        };
        let end_frame: u64 = match end_frame_str.parse() {
            Ok(v) => v,
            Err(_) => continue,
        };

        // FPS hint: {1}{1}23.976
        if start_frame == 1 && end_frame == 1 {
            if let Ok(hint) = text_raw.trim().parse::<f64>() {
                fps = hint;
                continue;
            }
        }

        let start_ms = (start_frame as f64 / fps * 1000.0).round() as u64;
        let end_ms = (end_frame as f64 / fps * 1000.0).round() as u64;
        // MicroDVD uses | as line separator
        let text = text_raw.replace('|', "\n");

        entries.push(SubtitleEntry {
            index,
            start_ms,
            end_ms,
            text,
        });
        index += 1;
    }

    entries
}

/// Parse a WebVTT (.vtt) file into subtitle entries.
/// Supports HH:MM:SS.mmm and MM:SS.mmm time formats.
pub fn parse_vtt(content: &str) -> Vec<SubtitleEntry> {
    let mut entries = Vec::new();
    let mut lines = content.lines().peekable();
    let mut index = 1u32;

    // Skip WEBVTT header and any header block (ends at first blank line)
    while let Some(line) = lines.peek() {
        if line.trim().is_empty() {
            lines.next();
            break;
        }
        lines.next();
    }

    while lines.peek().is_some() {
        // Skip blank lines
        while let Some(line) = lines.peek() {
            if line.trim().is_empty() {
                lines.next();
            } else {
                break;
            }
        }

        let first = match lines.next() {
            Some(l) => l.trim().to_string(),
            None => break,
        };
        if first.is_empty() {
            continue;
        }

        // First line may be a cue identifier (no "-->" in it) — skip it
        let time_line = if first.contains("-->") {
            first
        } else {
            match lines.next() {
                Some(l) => l.trim().to_string(),
                None => break,
            }
        };

        if !time_line.contains("-->") {
            continue;
        }

        // Strip cue settings after the end time (e.g. "align:start position:10%")
        let time_part = time_line.splitn(3, "-->").collect::<Vec<_>>();
        if time_part.len() < 2 {
            continue;
        }
        let start_ms = match parse_vtt_time(time_part[0].trim()) {
            Some(t) => t,
            None => continue,
        };
        // End time may have cue settings appended; take only first token
        let end_str = time_part[1].trim().split_whitespace().next().unwrap_or("");
        let end_ms = match parse_vtt_time(end_str) {
            Some(t) => t,
            None => continue,
        };

        let mut text_lines = Vec::new();
        while let Some(line) = lines.peek() {
            if line.trim().is_empty() {
                break;
            }
            text_lines.push(lines.next().unwrap().to_string());
        }
        if text_lines.is_empty() {
            continue;
        }

        entries.push(SubtitleEntry {
            index,
            start_ms,
            end_ms,
            text: text_lines.join("\n"),
        });
        index += 1;
    }

    entries
}

/// Parse VTT time string: HH:MM:SS.mmm or MM:SS.mmm
fn parse_vtt_time(s: &str) -> Option<u64> {
    let parts: Vec<&str> = s.splitn(3, ':').collect();
    match parts.len() {
        3 => {
            let h: u64 = parts[0].parse().ok()?;
            let m: u64 = parts[1].parse().ok()?;
            let (sec, ms) = parse_sec_ms(parts[2])?;
            Some(h * 3_600_000 + m * 60_000 + sec * 1000 + ms)
        }
        2 => {
            let m: u64 = parts[0].parse().ok()?;
            let (sec, ms) = parse_sec_ms(parts[1])?;
            Some(m * 60_000 + sec * 1000 + ms)
        }
        _ => None,
    }
}

/// Split "SS.mmm" into (seconds, milliseconds). The fraction is a decimal
/// fraction: "5" → 500 ms, "10" → 100 ms, "123456" → 123 ms, "" → 0 ms.
fn parse_sec_ms(s: &str) -> Option<(u64, u64)> {
    let (sec, frac) = s.split_once('.').unwrap_or((s, ""));
    let sec: u64 = sec.trim().parse().ok()?;
    if !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut digits: String = frac.chars().take(3).collect();
    if digits.is_empty() {
        return Some((sec, 0));
    }
    while digits.len() < 3 {
        digits.push('0');
    }
    Some((sec, digits.parse().ok()?))
}

/// Parse an ASS/SSA (.ass/.ssa) file into subtitle entries.
/// Reads `Dialogue:` lines from the [Events] section and strips inline tags.
pub fn parse_ass(content: &str) -> Vec<SubtitleEntry> {
    let mut entries = Vec::new();
    let mut index = 1u32;
    // Find column positions from the Format: line
    let mut start_col = 1usize;
    let mut end_col = 2usize;
    let mut text_col = 9usize;

    for line in content.lines() {
        let line = line.trim();
        if line.starts_with("Format:") {
            let cols: Vec<&str> = line["Format:".len()..].split(',').map(str::trim).collect();
            for (i, col) in cols.iter().enumerate() {
                match *col {
                    "Start" => start_col = i,
                    "End" => end_col = i,
                    "Text" => text_col = i,
                    _ => {}
                }
            }
            continue;
        }
        if !line.starts_with("Dialogue:") {
            continue;
        }
        // Split into exactly text_col+1 fields (text may contain commas)
        let fields: Vec<&str> = line["Dialogue:".len()..]
            .splitn(text_col + 1, ',')
            .map(str::trim)
            .collect();
        if fields.len() <= text_col {
            continue;
        }
        let start_ms = match parse_ass_time(fields[start_col]) {
            Some(t) => t,
            None => continue,
        };
        let end_ms = match parse_ass_time(fields[end_col]) {
            Some(t) => t,
            None => continue,
        };
        let raw_text = fields[text_col];
        let text = strip_ass_tags(raw_text);
        if text.is_empty() {
            continue;
        }
        entries.push(SubtitleEntry {
            index,
            start_ms,
            end_ms,
            text,
        });
        index += 1;
    }

    // ASS files are not always sorted
    entries.sort_by_key(|e| e.start_ms);
    // Re-number after sort
    for (i, e) in entries.iter_mut().enumerate() {
        e.index = (i + 1) as u32;
    }

    entries
}

/// Parse ASS time: h:mm:ss.cc (centiseconds)
fn parse_ass_time(s: &str) -> Option<u64> {
    let parts: Vec<&str> = s.splitn(3, ':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h: u64 = parts[0].parse().ok()?;
    let m: u64 = parts[1].parse().ok()?;
    let (sec, cs) = parse_sec_ms(parts[2])?;
    // cs here is parsed as milliseconds but ASS uses centiseconds — correct:
    // parse_sec_ms("05.10") → (5, 100ms) but ASS "05.10" means 5.10s = 5100ms ✓
    // parse_sec_ms("05.1")  → (5, 100ms) which is correct for centiseconds too
    // Actually parse_sec_ms returns frac*10 for 1-digit, *100? No, let me re-check:
    // "05.10" → frac="10", len=2 → 10*10=100ms → 5100ms total. ASS "05.10" = 5.10s = 5100ms ✓
    // "05.01" → frac="01", len=2 → 1*10=10ms  → 5010ms total. ASS "05.01" = 5.01s = 5010ms ✓
    Some(h * 3_600_000 + m * 60_000 + sec * 1000 + cs)
}

/// Remove ASS/SSA inline override tags ({...}) and convert soft line breaks.
fn strip_ass_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => in_tag = true,
            '}' => in_tag = false,
            '\\' if !in_tag => {
                // \N, \n → newline; \h → non-breaking space
                match chars.peek() {
                    Some('N') | Some('n') => {
                        out.push('\n');
                        chars.next();
                    }
                    Some('h') => {
                        out.push(' ');
                        chars.next();
                    }
                    _ => out.push(c),
                }
            }
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.trim().to_string()
}

/// A single vote from one detection algorithm
#[derive(Debug, Clone)]
pub struct EncodingVote {
    pub algorithm: &'static str,
    pub encoding: String,
    pub confidence: f32,
}

/// Full result of encoding detection with details for tooltip display
#[derive(Debug, Clone)]
pub struct EncodingDetectionResult {
    pub encoding: String, // "UTF-8", "WINDOWS-1250", "WINDOWS-1251", "ISO-8859-2"
    pub method: String,
    pub confidence: f32,
    pub votes: Vec<EncodingVote>,
}

impl EncodingDetectionResult {
    pub fn forced(encoding: &str) -> Self {
        Self {
            encoding: encoding.to_string(),
            method: "Manually selected".to_string(),
            confidence: 1.0,
            votes: Vec::new(),
        }
    }

    pub fn tooltip_text(&self) -> String {
        let mut lines = Vec::new();
        lines.push(format!(
            "Encoding: {} ({:.0}%)",
            self.encoding,
            self.confidence * 100.0
        ));
        lines.push(format!("Method: {}", self.method));
        if !self.votes.is_empty() {
            lines.push(String::new());
            lines.push("Algorithm votes:".to_string());
            for vote in &self.votes {
                lines.push(format!(
                    "  \u{2022} {}: {} ({:.0}%)",
                    vote.algorithm,
                    normalize_encoding_display(&vote.encoding),
                    vote.confidence * 100.0
                ));
            }
        }
        lines.join("\n")
    }
}

fn normalize_encoding(raw: &str) -> String {
    match raw.to_lowercase().as_str() {
        "utf-8" | "ascii" | "utf8" => "UTF-8".to_string(),
        "windows-1250" | "cp1250" => "WINDOWS-1250".to_string(),
        "windows-1251" | "cp1251" => "WINDOWS-1251".to_string(),
        "iso-8859-1" | "iso8859-1" | "latin1" | "iso-8859-2" | "iso8859-2" | "latin2" => {
            "ISO-8859-2".to_string()
        }
        other => other.to_uppercase(),
    }
}

fn normalize_encoding_display(raw: &str) -> String {
    match raw.to_lowercase().as_str() {
        "utf-8" | "ascii" | "utf8" => "UTF-8".to_string(),
        "windows-1250" | "cp1250" => "CP1250".to_string(),
        "windows-1251" | "cp1251" => "CP1251".to_string(),
        "iso-8859-1" | "iso8859-1" | "latin1" | "iso-8859-2" | "iso8859-2" | "latin2" => {
            "ISO-8859-2".to_string()
        }
        other => other.to_uppercase(),
    }
}

/// Map encoding name to combo row index (UTF-8=0, CP1250=1, CP1251=2, ISO-8859-2=3)
pub fn encoding_to_combo_index(encoding: &str) -> u32 {
    match encoding.to_uppercase().as_str() {
        "WINDOWS-1250" | "CP1250" => 1,
        "WINDOWS-1251" | "CP1251" => 2,
        "ISO-8859-2" | "ISO-8859-1" => 3,
        _ => 0,
    }
}

/// Map combo row index to canonical encoding name
pub fn combo_index_to_encoding(idx: u32) -> &'static str {
    match idx {
        1 => "WINDOWS-1250",
        2 => "WINDOWS-1251",
        3 => "ISO-8859-2",
        _ => "UTF-8",
    }
}

/// Detect encoding of subtitle data (whole file, no sampling).
///
/// 1. BOM → immediate answer.
/// 2. Whole file is valid UTF-8 → UTF-8 (a CP125x file with any š/đ/č/ć/ž or Cyrillic
///    is practically never valid UTF-8, while sampling only the first few KB used to
///    misdetect files whose first part is pure ASCII).
/// 3. Otherwise decode with CP1250 / CP1251 / ISO-8859-2 and score each by how the
///    words look: a word with non-ASCII letters is "clean" if it belongs entirely to the
///    expected script (Latin + čćđšž for CP1250/ISO-8859-2, only Cyrillic for CP1251),
///    "mixed" otherwise. Control characters (e.g. CP1250 š/ž read as ISO-8859-2) count
///    as mixed. Highest clean − mixed wins; ties prefer CP1250 > CP1251 > ISO-8859-2.
pub fn detect_subtitle_encoding(data: &[u8]) -> EncodingDetectionResult {
    if data.is_empty() {
        return EncodingDetectionResult {
            encoding: "UTF-8".to_string(),
            method: "Default for empty file".to_string(),
            confidence: 1.0,
            votes: Vec::new(),
        };
    }

    if let Some(bom_enc) = detect_bom(data) {
        let normalized = normalize_encoding(&bom_enc);
        return EncodingDetectionResult {
            encoding: normalized.clone(),
            method: "BOM detection".to_string(),
            confidence: 1.0,
            votes: vec![EncodingVote {
                algorithm: "BOM",
                encoding: normalized,
                confidence: 1.0,
            }],
        };
    }

    if std::str::from_utf8(data).is_ok() {
        let method = if data.is_ascii() {
            "ASCII only (whole file)"
        } else {
            "Valid UTF-8 (whole file)"
        };
        return EncodingDetectionResult {
            encoding: "UTF-8".to_string(),
            method: method.to_string(),
            confidence: 1.0,
            votes: Vec::new(),
        };
    }

    // (canonical name, encoding, is_cyrillic, display label)
    let candidates: [(&str, &'static encoding_rs::Encoding, bool, &'static str); 3] = [
        ("WINDOWS-1250", encoding_rs::WINDOWS_1250, false, "CP1250 words"),
        ("WINDOWS-1251", encoding_rs::WINDOWS_1251, true, "CP1251 words"),
        ("ISO-8859-2", encoding_rs::ISO_8859_2, false, "ISO-8859-2 words"),
    ];

    let mut best: Option<(usize, i64)> = None;
    let mut votes = Vec::new();
    let mut scores = Vec::new();
    for (i, (name, enc, cyrillic, label)) in candidates.iter().enumerate() {
        let (text, _) = enc.decode_without_bom_handling(data);
        let (clean, mixed) = score_words(&text, *cyrillic);
        let score = clean as i64 - mixed as i64;
        let total = (clean + mixed).max(1);
        votes.push(EncodingVote {
            algorithm: label,
            encoding: name.to_string(),
            confidence: clean as f32 / total as f32,
        });
        scores.push((clean, mixed));
        if best.map_or(true, |(_, s)| score > s) {
            best = Some((i, score));
        }
    }

    let (idx, _) = best.unwrap_or((0, 0));
    let (clean, mixed) = scores[idx];
    EncodingDetectionResult {
        encoding: candidates[idx].0.to_string(),
        method: format!("Word script analysis ({} clean / {} mixed words)", clean, mixed),
        confidence: clean as f32 / (clean + mixed).max(1) as f32,
        votes,
    }
}

/// Count (clean, mixed) words in `text` for the given script. Only words containing
/// non-ASCII letters are counted; stray control characters count as mixed.
fn score_words(text: &str, cyrillic: bool) -> (usize, usize) {
    const LATIN_EXTRA: &str = "čćđšžČĆĐŠŽ";
    let is_cyr = |c: char| ('\u{0400}'..='\u{04FF}').contains(&c);
    let mut clean = 0usize;
    let mut mixed = 0usize;
    let mut word = String::new();
    let flush = |word: &mut String, clean: &mut usize, mixed: &mut usize| {
        if word.chars().any(|c| !c.is_ascii()) {
            let ok = if cyrillic {
                word.chars().all(is_cyr)
            } else {
                word.chars().all(|c| c.is_ascii() || LATIN_EXTRA.contains(c))
            };
            if ok {
                *clean += 1;
            } else {
                *mixed += 1;
            }
        }
        word.clear();
    };
    for c in text.chars() {
        if c.is_alphabetic() {
            word.push(c);
        } else {
            flush(&mut word, &mut clean, &mut mixed);
            if !c.is_ascii() && c.is_control() {
                mixed += 1;
            }
        }
    }
    flush(&mut word, &mut clean, &mut mixed);
    (clean, mixed)
}

fn detect_bom(bytes: &[u8]) -> Option<String> {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Some("utf-8".to_string());
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return Some("utf-16le".to_string());
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return Some("utf-16be".to_string());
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
    let enc = match encoding_name.to_uppercase().as_str() {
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

/// Parse SRT time format to milliseconds: `HH:MM:SS,mmm` (also `.` instead of `,`,
/// missing milliseconds, and 1–2 ms digits read as an integer like ffmpeg/mpv do).
pub fn parse_srt_time(time_str: &str) -> Option<u64> {
    let s = time_str.trim();
    let (hms, ms) = match s.rfind([',', '.']) {
        Some(i) => (&s[..i], &s[i + 1..]),
        None => (s, ""),
    };
    let mut parts = hms.split(':');
    let (Some(h), Some(m), Some(sec), None) = (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    let hours: u64 = h.trim().parse().ok()?;
    let minutes: u64 = m.trim().parse().ok()?;
    let seconds: u64 = sec.trim().parse().ok()?;
    let millis: u64 = if ms.is_empty() {
        0
    } else if ms.len() <= 3 && ms.bytes().all(|b| b.is_ascii_digit()) {
        ms.parse().ok()?
    } else if ms.bytes().all(|b| b.is_ascii_digit()) {
        ms[..3].parse().ok()?
    } else {
        return None;
    };

    Some(hours * 3_600_000 + minutes * 60_000 + seconds * 1_000 + millis)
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
            return result.round().max(0.0) as u64;
        }
    }

    original
}

/// Apply a uniform time shift to all subtitle entries.
pub fn apply_global_offset(entries: &mut [SubtitleEntry], offset_ms: i64) {
    for entry in entries.iter_mut() {
        entry.start_ms = (entry.start_ms as i64 + offset_ms).max(0) as u64;
        entry.end_ms = (entry.end_ms as i64 + offset_ms).max(0) as u64;
    }
}

/// Result of auto-sync with FPS correction.
#[derive(Debug, Clone)]
pub struct FpsSyncResult {
    pub offset_ms: i64,
    pub scale: f64,
    pub fps_label: String,
    pub match_ratio: f64,
}

/// Apply linear time correction: new_time = time * scale + offset.
pub fn apply_linear_sync(entries: &mut [SubtitleEntry], offset_ms: i64, scale: f64) {
    for entry in entries.iter_mut() {
        entry.start_ms = ((entry.start_ms as f64 * scale) as i64 + offset_ms).max(0) as u64;
        entry.end_ms = ((entry.end_ms as f64 * scale) as i64 + offset_ms).max(0) as u64;
    }
}

/// A segment in piecewise sync: a contiguous range of subtitles sharing one correction.
#[derive(Debug, Clone)]
pub struct PiecewiseSegment {
    pub sub_start_idx: usize,
    pub sub_end_idx: usize, // exclusive
    pub offset_ms: i64,
    pub scale: f64,         // 1.0 = offset only, != 1.0 = FPS correction
    pub fps_label: String,  // e.g. "25→23.976" or "" for offset-only
    pub match_ratio: f64,
}

/// Result of piecewise auto-sync.
#[derive(Debug, Clone)]
pub struct PiecewiseResult {
    pub segments: Vec<PiecewiseSegment>,
    pub match_ratio: f64, // overall weighted match
    pub num_discontinuities: usize,
}


/// Offset search in a narrow range. Coarse 200ms step, fine 50ms, ultra-fine 10ms.
pub(crate) fn narrow_offset_search(
    sub_starts: &[f64],
    sorted_vad: &[f64],
    tolerance_ms: f64,
    min_offset: i64,
    max_offset: i64,
) -> (i64, f64) {
    if sub_starts.is_empty() {
        return (0, 0.0);
    }

    let count_matches = |offset: f64| -> usize {
        sub_starts
            .iter()
            .filter(|&&s| {
                let shifted = s + offset;
                let idx = sorted_vad.partition_point(|&v| v < shifted);
                (idx > 0 && (sorted_vad[idx - 1] - shifted).abs() < tolerance_ms)
                    || (idx < sorted_vad.len()
                        && (sorted_vad[idx] - shifted).abs() < tolerance_ms)
            })
            .count()
    };

    let mut best_offset: i64 = min_offset;
    let mut best_count: usize = 0;

    // Coarse: 200ms step
    let mut step = min_offset;
    while step <= max_offset {
        let c = count_matches(step as f64);
        if c > best_count {
            best_count = c;
            best_offset = step;
        }
        step += 200;
    }

    // Fine: ±2s around peak, 50ms step
    for s in ((best_offset - 2000)..=(best_offset + 2000)).step_by(50) {
        if s < min_offset || s > max_offset { continue; }
        let c = count_matches(s as f64);
        if c > best_count {
            best_count = c;
            best_offset = s;
        }
    }

    // Ultra-fine: ±500ms around peak, 10ms step
    for s in ((best_offset - 500)..=(best_offset + 500)).step_by(10) {
        if s < min_offset || s > max_offset { continue; }
        let c = count_matches(s as f64);
        if c > best_count {
            best_count = c;
            best_offset = s;
        }
    }

    let ratio = best_count as f64 / sub_starts.len() as f64;
    (best_offset, ratio)
}


/// Apply piecewise result: per-segment offset and optional FPS scale.
pub fn apply_piecewise_result(entries: &mut [SubtitleEntry], result: &PiecewiseResult) {
    for seg in &result.segments {
        // Ranges come from the entries Find saw; never index past the current list.
        let end = seg.sub_end_idx.min(entries.len());
        let start = seg.sub_start_idx.min(end);
        for entry in entries[start..end].iter_mut() {
            if (seg.scale - 1.0).abs() < 0.001 {
                // Offset only
                entry.start_ms = (entry.start_ms as i64 + seg.offset_ms).max(0) as u64;
                entry.end_ms = (entry.end_ms as i64 + seg.offset_ms).max(0) as u64;
            } else {
                // Scale + offset
                entry.start_ms = ((entry.start_ms as f64 * seg.scale) as i64 + seg.offset_ms).max(0) as u64;
                entry.end_ms = ((entry.end_ms as f64 * seg.scale) as i64 + seg.offset_ms).max(0) as u64;
            }
        }
    }
}

/// Result of guided sync: detected break points as sync point candidates.
#[derive(Debug, Clone)]
pub struct GuidedSyncResult {
    pub sync_points: Vec<SyncPoint>,
    pub num_breaks: usize,
}

/// Guided sync: detect break points using VAD analysis and insert sync points.
///
/// If manual sync points are provided (≥2), uses them to derive global scale/offset.
/// Otherwise, uses VAD cross-correlation to find the best global transform.
/// Then slides a window through the subtitles to find where alignment drops,
/// indicating a discontinuity (ad break, scene cut).
/// Returns sync points at break boundaries for the user to review before applying.
pub fn find_guided_sync_points(
    sub_starts: &[u64],
    vad_starts: &[u64],
    manual_sync_points: &[SyncPoint],
    tolerance_ms: f64,
) -> Option<GuidedSyncResult> {
    if sub_starts.len() < 20 || vad_starts.is_empty() || manual_sync_points.len() < 2 {
        return None;
    }

    let mut sorted_vad: Vec<f64> = vad_starts.iter().map(|&v| v as f64).collect();
    sorted_vad.sort_by(|a, b| a.partial_cmp(b).unwrap());

    // Step 1: Least-squares linear regression through ALL manual sync points
    // Fit: target_ms = scale * original_ms + offset
    let n = manual_sync_points.len() as f64;
    let sum_x: f64 = manual_sync_points.iter().map(|p| p.original_ms as f64).sum();
    let sum_y: f64 = manual_sync_points.iter().map(|p| p.target_ms as f64).sum();
    let sum_xx: f64 = manual_sync_points.iter().map(|p| (p.original_ms as f64).powi(2)).sum();
    let sum_xy: f64 = manual_sync_points.iter().map(|p| p.original_ms as f64 * p.target_ms as f64).sum();
    let denom = n * sum_xx - sum_x * sum_x;
    let (global_scale, global_offset) = if denom.abs() > 1e-6 {
        let s = (n * sum_xy - sum_x * sum_y) / denom;
        let o = (sum_y - s * sum_x) / n;
        (s, o as i64)
    } else {
        // Degenerate case (all points at same original_ms): use as pure offset
        let avg_diff = (sum_y - sum_x) / n;
        (1.0, avg_diff as i64)
    };

    // Step 2: Compute residuals — for each subtitle, find distance to nearest VAD segment
    // after applying the global transform. This gives a per-subtitle "error" signal.
    let aligned: Vec<f64> = sub_starts.iter()
        .map(|&s| s as f64 * global_scale + global_offset as f64)
        .collect();

    // Signed residual: positive = subtitle is AFTER nearest VAD, negative = BEFORE
    let residuals: Vec<f64> = aligned.iter().map(|&a| {
        let idx = sorted_vad.partition_point(|&v| v < a);
        let dist_left = if idx > 0 { a - sorted_vad[idx - 1] } else { f64::MAX };
        let dist_right = if idx < sorted_vad.len() { sorted_vad[idx] - a } else { f64::MAX };
        if dist_left.abs() <= dist_right.abs() {
            dist_left  // positive: sub is after VAD
        } else {
            -dist_right // negative: sub is before VAD
        }
    }).collect();

    // Step 3: Smooth residuals with median filter (window=7) to remove noise
    let median_window = 7.min(residuals.len());
    let smoothed: Vec<f64> = (0..residuals.len()).map(|i| {
        let start = i.saturating_sub(median_window / 2);
        let end = (i + median_window / 2 + 1).min(residuals.len());
        let mut window: Vec<f64> = residuals[start..end].to_vec();
        window.sort_by(|a, b| a.partial_cmp(b).unwrap());
        window[window.len() / 2]
    }).collect();

    // Step 4: Detect step changes in the smoothed residual signal
    // A break is where the residual jumps by more than a threshold
    // Use derivative (difference between consecutive smoothed values averaged over a small window)
    let diff_window = 5.min(smoothed.len() / 4).max(1);
    let jump_threshold = 1500.0; // ms — minimum jump to count as a break

    let mut break_candidates: Vec<(usize, f64)> = Vec::new(); // (index, jump_magnitude)

    for i in diff_window..smoothed.len().saturating_sub(diff_window) {
        // Average residual in left neighborhood vs right neighborhood
        let left_avg: f64 = smoothed[i - diff_window..i].iter().sum::<f64>() / diff_window as f64;
        let right_avg: f64 = smoothed[i..i + diff_window].iter().sum::<f64>() / diff_window as f64;
        let jump = (right_avg - left_avg).abs();

        if jump > jump_threshold {
            break_candidates.push((i, jump));
        }
    }

    if break_candidates.is_empty() {
        return None;
    }

    // Merge nearby candidates — keep the one with largest jump in each cluster (within 15 indices)
    let mut breaks: Vec<(usize, f64)> = Vec::new();
    for &(idx, mag) in &break_candidates {
        if let Some(last) = breaks.last_mut() {
            if idx - last.0 < 15 {
                if mag > last.1 {
                    *last = (idx, mag);
                }
                continue;
            }
        }
        breaks.push((idx, mag));
    }

    if breaks.is_empty() {
        return None;
    }

    // Step 5: Build segments from break points and find local offsets
    let mut segments: Vec<(usize, usize)> = Vec::new();
    let mut prev = 0;
    for &(b, _) in &breaks {
        segments.push((prev, b));
        prev = b;
    }
    segments.push((prev, sub_starts.len()));

    // Build sync points at break boundaries only (user has anchors at start/end)
    let manual_indices: std::collections::HashSet<usize> = manual_sync_points.iter()
        .map(|p| p.subtitle_index).collect();

    let mut sync_points: Vec<SyncPoint> = Vec::new();

    for (i, &(seg_start, seg_end)) in segments.iter().enumerate() {
        if i == 0 || seg_start >= seg_end || seg_end > sub_starts.len() {
            continue;
        }

        if manual_indices.contains(&seg_start) {
            continue;
        }

        // Find optimal local offset for this segment
        let seg_subs: Vec<f64> = sub_starts[seg_start..seg_end].iter()
            .map(|&s| s as f64 * global_scale)
            .collect();
        let search_min = global_offset - 60_000;
        let search_max = global_offset + 60_000;
        let (local_offset, _) = narrow_offset_search(
            &seg_subs, &sorted_vad, tolerance_ms, search_min, search_max,
        );

        let original_ms = sub_starts[seg_start];
        let target_ms = ((original_ms as f64 * global_scale) as i64 + local_offset).max(0) as u64;

        sync_points.push(SyncPoint {
            subtitle_index: seg_start,
            original_ms,
            target_ms,
        });
    }

    if sync_points.is_empty() {
        return None;
    }

    let num_breaks = breaks.len();
    Some(GuidedSyncResult {
        sync_points,
        num_breaks,
    })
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

/// Serialize subtitle entries in the given format ("srt", "vtt", "ass", "ssa", "sub").
/// `fps` is used only for MicroDVD (.sub); the value is written as the `{1}{1}fps` hint.
/// Line endings are always LF here (the caller converts).
pub fn serialize_subtitles(entries: &[SubtitleEntry], format: &str, fps: f64) -> String {
    match format {
        "vtt" => serialize_vtt(entries),
        "ass" => serialize_ass(entries, false),
        "ssa" => serialize_ass(entries, true),
        "sub" => serialize_microdvd(entries, fps),
        _ => serialize_srt(entries),
    }
}

fn format_vtt_time(ms: u64) -> String {
    format_srt_time(ms).replace(',', ".")
}

/// ASS/SSA time: H:MM:SS.cc (centiseconds)
fn format_ass_time(ms: u64) -> String {
    let cs = ms / 10;
    format!(
        "{}:{:02}:{:02}.{:02}",
        cs / 360_000,
        (cs % 360_000) / 6_000,
        (cs % 6_000) / 100,
        cs % 100
    )
}

pub fn serialize_vtt(entries: &[SubtitleEntry]) -> String {
    let mut out = String::from("WEBVTT\n");
    for (i, e) in entries.iter().enumerate() {
        out.push_str(&format!(
            "\n{}\n{} --> {}\n{}\n",
            i + 1,
            format_vtt_time(e.start_ms),
            format_vtt_time(e.end_ms),
            // <i>/<b>/<u> are valid WebVTT; other tags (e.g. <font>) are not
            strip_tags_except(&e.text, &["i", "b", "u"])
        ));
    }
    out
}

pub fn serialize_ass(entries: &[SubtitleEntry], ssa: bool) -> String {
    let mut out = String::new();
    if ssa {
        out.push_str(
            "[Script Info]\nScriptType: v4.00\nPlayResX: 1920\nPlayResY: 1080\n\n\
             [V4 Styles]\n\
             Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, TertiaryColour, BackColour, Bold, Italic, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, AlphaLevel, Encoding\n\
             Style: Default,Arial,64,16777215,255,0,0,0,0,1,3,1,2,40,40,50,0,1\n\n\
             [Events]\n\
             Format: Marked, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        );
    } else {
        out.push_str(
            "[Script Info]\nScriptType: v4.00+\nPlayResX: 1920\nPlayResY: 1080\nWrapStyle: 0\nScaledBorderAndShadow: yes\n\n\
             [V4+ Styles]\n\
             Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
             Style: Default,Arial,64,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,3,1,2,40,40,50,1\n\n\
             [Events]\n\
             Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        );
    }
    let first = if ssa { "Marked=0" } else { "0" };
    for e in entries {
        let mut text = e.text.clone();
        for (html, ass) in [
            ("<i>", "{\\i1}"),
            ("</i>", "{\\i0}"),
            ("<b>", "{\\b1}"),
            ("</b>", "{\\b0}"),
            ("<u>", "{\\u1}"),
            ("</u>", "{\\u0}"),
        ] {
            text = text.replace(html, ass);
        }
        let text = strip_html_tags(&text).replace('\n', "\\N");
        out.push_str(&format!(
            "Dialogue: {},{},{},Default,,0,0,0,,{}\n",
            first,
            format_ass_time(e.start_ms),
            format_ass_time(e.end_ms),
            text
        ));
    }
    out
}

pub fn serialize_microdvd(entries: &[SubtitleEntry], fps: f64) -> String {
    let fps = if fps.is_finite() && fps > 0.0 { fps } else { 25.0 };
    let frame = |ms: u64| (ms as f64 * fps / 1000.0).round() as u64;
    let mut out = format!("{{1}}{{1}}{}\n", (fps * 1000.0).round() / 1000.0);
    for e in entries {
        out.push_str(&format!(
            "{{{}}}{{{}}}{}\n",
            frame(e.start_ms),
            frame(e.end_ms),
            strip_html_tags(&e.text).replace('\n', "|")
        ));
    }
    out
}

/// Remove HTML-like tags except the listed ones (e.g. keep <i>, drop <font …>).
fn strip_tags_except(text: &str, keep: &[&str]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        let Some(gt) = rest[lt..].find('>') else {
            out.push_str(&rest[lt..]);
            return out;
        };
        let tag = &rest[lt..lt + gt + 1];
        let name = tag
            .trim_start_matches('<')
            .trim_start_matches('/')
            .trim_end_matches('>')
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if keep.contains(&name.as_str()) {
            out.push_str(tag);
        }
        rest = &rest[lt + gt + 1..];
    }
    out.push_str(rest);
    out
}

/// Apply line ending ("LF", "CRLF", "CR") to LF-only text.
pub fn apply_line_ending(text: &str, line_ending: &str) -> String {
    match line_ending {
        "CRLF" => text.replace('\n', "\r\n"),
        "CR" => text.replace('\n', "\r"),
        _ => text.to_string(),
    }
}

/// Write a file atomically: temp file in the same directory → fsync → rename over
/// the target (+ fsync of the directory). A crash, power loss or full disk while
/// writing leaves either the old or the new file — never a truncated one.
/// - Symlinks are followed: the real file is replaced, the link stays.
/// - Permissions of an existing target are kept.
/// - If the atomic path fails (e.g. directory not writable while the file is,
///   filesystems without rename), falls back to a plain in-place write.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    match write_atomic_inner(path, bytes) {
        Ok(()) => Ok(()),
        Err(e) => {
            app_log!("[write] atomic write of {} failed ({}), writing in place", path.display(), e);
            std::fs::write(path, bytes)
        }
    }
}

fn write_atomic_inner(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = target
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = target.file_name().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "path has no file name")
    })?;
    let tmp = dir.join(format!(
        ".{}.{}.tmp",
        name.to_string_lossy(),
        std::process::id()
    ));
    let _ = std::fs::remove_file(&tmp); // stale leftover from a crash

    let result = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        file.write_all(bytes)?;
        if let Ok(meta) = std::fs::metadata(&target) {
            file.set_permissions(meta.permissions())?;
        }
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, &target)?;
        if let Ok(d) = std::fs::File::open(dir) {
            let _ = d.sync_all();
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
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

// ---------------------------------------------------------------------------
// Dužina teksta titla (QC: max chars per line, prelamanje)
// ---------------------------------------------------------------------------

/// Broj znakova u tekstu — NE bajtova. `str::len()` vraća UTF-8 bajtove, pa bi
/// š/č/ć/ž/đ brojao kao 2, ćirilicu kao 2, "…" kao 3. Standard (42 znaka po
/// redu) broji svako slovo kao jedan znak, sa kvačicom ili bez.
pub fn char_len(s: &str) -> usize {
    s.chars().count()
}

/// Razmak ispred crtice nove replike: "Kako ide? - Dobro." — crtica posle kraja
/// rečenice (`. ? ! …`, i navodnika), ne crtica usred rečenice ("ono - bitno").
fn is_dialogue_break(text: &str, space_byte: usize) -> bool {
    let next = text[space_byte + 1..].chars().next();
    let prev = text[..space_byte].trim_end().chars().last();
    matches!(next, Some('-' | '–' | '—'))
        && matches!(prev, Some('.' | '?' | '!' | '…' | '"' | '»' | '“' | '”'))
}

/// Najbolja tačka preloma u 2 reda: razmak takav da obe polovine imaju
/// ≤ `max_chars` znakova, a razlika u dužini je najmanja.
/// Prelom ispred nove replike ("Tekst. -Drugi govornik") ima prednost kad god
/// obe polovine staju — svaki govornik u svom redu, i kad nije na sredini.
/// Vraća BAJT-indeks razmaka (za sečenje `&text[..i]` / `&text[i + 1..]`).
pub fn best_balanced_split(text: &str, max_chars: usize) -> Option<usize> {
    let total = char_len(text);
    let mut best = None;
    let mut best_key = (true, usize::MAX); // (nije dijalog, razlika) — manje je bolje
    for (char_idx, (byte_idx, ch)) in text.char_indices().enumerate() {
        if ch == ' ' {
            let l1 = char_idx;
            let l2 = total - char_idx - 1;
            let key = (!is_dialogue_break(text, byte_idx), l1.abs_diff(l2));
            if l1 <= max_chars && l2 <= max_chars && key < best_key {
                best_key = key;
                best = Some(byte_idx);
            }
        }
    }
    best
}

/// Ako tekst ne staje u jedan red od `max_chars`, ili su u njemu dve replike
/// ("Kako ide? - Dobro."), prelomi ga u 2 reda (≤ `max_chars` svaki); ako ne
/// može, vraća tekst nepromenjen.
pub fn rebalance_to_two_lines(text: &str, max_chars: usize) -> String {
    let has_dialogue = text.char_indices().any(|(i, c)| c == ' ' && is_dialogue_break(text, i));
    if char_len(text) <= max_chars && !has_dialogue {
        return text.to_string();
    }
    match best_balanced_split(text, max_chars) {
        Some(pos) if char_len(text) > max_chars || is_dialogue_break(text, pos) => {
            format!("{}\n{}", &text[..pos], &text[pos + 1..])
        }
        _ => text.to_string(),
    }
}

/// Dužina reda kakvu gledalac vidi: bez `<i>`/`<b>`/`<font …>` i ASS `{\…}` tagova.
/// Usamljeno `<` (npr. "a < b") nije tag i broji se.
pub fn visible_char_len(line: &str) -> usize {
    static TAGS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"<[^<>]*>|\{\\[^{}]*\}").unwrap()
    });
    char_len(&TAGS.replace_all(line, ""))
}

/// Najmanji razmak između titlova (ms) — QC standard.
pub const MIN_GAP_MS: u64 = 80;

/// Titlovi sa vremenom 00:00:00,000 → 00:00:00,000 (neispravni; QC ih preskače).
pub fn is_invalid_timestamp(e: &SubtitleEntry) -> bool {
    e.start_ms == 0 && e.end_ms == 0
}

/// Overlap / prekratak razmak: označava OBA titla para u kome sledeći počinje
/// pre kraja prethodnog ili manje od `min_gap` posle njega. Jedno mesto istine
/// za QC karticu, bedž i filter (ranije su postojale dve različite petlje).
pub fn overlap_flags(entries: &[SubtitleEntry], min_gap: u64) -> Vec<bool> {
    let n = entries.len();
    let mut flags = vec![false; n];
    for i in 0..n {
        if is_invalid_timestamp(&entries[i]) { continue; }
        for j in (i + 1)..n {
            if is_invalid_timestamp(&entries[j]) { continue; }
            // Titl j počinje pre kraja titla i, ili manje od min_gap posle njega.
            // Lista je uređena po startu, pa čim je j dovoljno daleko — i svi posle njega.
            if entries[j].start_ms < entries[i].end_ms + min_gap {
                flags[i] = true;
                flags[j] = true;
            } else {
                break;
            }
        }
    }
    flags
}

/// Ispravka overlap-a i kratkih razmaka između susednih titlova.
/// Razmak od `min_gap` se dobija skraćivanjem kraja prethodnog titla, ali bez
/// spuštanja ispod `min_dur`: tada se kasnije pomera početak sledećeg (ako on
/// to može da podnese), a u krajnjem slučaju se razlika deli na oba.
/// Ranije: uvek kraj prethodnog + svaki takav titl duži od 4 s skraćen na 4 s
/// (gubilo se i po 4 s vremena za čitanje zbog razmaka od 2 ms).
/// Vraća broj ispravljenih parova.
pub fn fix_overlaps(entries: &mut [SubtitleEntry], min_gap: u64, min_dur: u64) -> usize {
    let mut fixed = 0;
    for i in 0..entries.len().saturating_sub(1) {
        let j = i + 1;
        if is_invalid_timestamp(&entries[i]) || is_invalid_timestamp(&entries[j]) { continue; }
        if entries[j].start_ms >= entries[i].end_ms + min_gap {
            continue;
        }
        let dur = |e: &SubtitleEntry| e.end_ms.saturating_sub(e.start_ms);
        // Koliko treba "odvojiti" između kraja i i početka j
        let need = (entries[i].end_ms + min_gap).saturating_sub(entries[j].start_ms);
        // Koliko svaki može da da, a da ne padne ispod min_dur
        let i_can = dur(&entries[i]).saturating_sub(min_dur).min(need);
        let j_can = dur(&entries[j]).saturating_sub(min_dur);
        let (cut_i, push_j) = if i_can >= need {
            (need, 0)
        } else if i_can + j_can >= need {
            (i_can, need - i_can)
        } else {
            // Ni zajedno ne mogu da ostanu ≥ min_dur — razmak ipak ima prednost
            // (preklapanje je gore od kratkog titla); podeli ravnomerno.
            let half = need / 2;
            (need - half, half)
        };
        entries[i].end_ms = entries[i].end_ms.saturating_sub(cut_i).max(entries[i].start_ms);
        entries[j].start_ms = (entries[j].start_ms + push_j).min(entries[j].end_ms);
        fixed += 1;
    }
    fixed
}

/// Najviše koliko titl sme da se pojavi PRE nego što je bio (produženje unazad
/// kod min trajanja). Početak titla je ono po čemu auto-sync i VAD boje mere
/// poklapanje sa govorom; 250 ms je granica "dobrog" (zelenog) poklapanja, pa
/// ispravka ne može da pokvari poravnanje sa zvukom.
pub const MAX_LEAD_IN_MS: u64 = 250;

/// Ishod ispravke minimalnog trajanja.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct MinDurFix {
    pub extended: usize,
    pub merged: usize,
    pub unfixable: usize,
}

/// Ispravka prekratkih titlova:
/// 1. produži kraj unapred koliko dozvoljava razmak do sledećeg (uz `min_gap`),
/// 2. ostatak uzmi pomeranjem početka unazad u razmak do prethodnog
///    (najviše `MAX_LEAD_IN_MS`, da se ne pokvari poklapanje sa govorom),
/// 3. tek ako i dalje ne staje — spoji sa susednim, ali SAMO ako spojeni tekst
///    staje u 2 reda ≤ `max_chars` (inače bi spajanje napravilo novu grešku),
/// 4. inače ostaje (unfixable).
/// Ranije: produženje samo ako ceo potreban deo staje unapred, pa odmah spajanje
/// dve rečenice/govornika bez provere dužine.
pub fn fix_min_duration(entries: &mut Vec<SubtitleEntry>, min_dur: u64, min_gap: u64, max_chars: usize) -> MinDurFix {
    let mut out = MinDurFix::default();
    let mut i = 0;
    while i < entries.len() {
        if is_invalid_timestamp(&entries[i]) { i += 1; continue; }
        let dur = entries[i].end_ms.saturating_sub(entries[i].start_ms);
        if dur >= min_dur { i += 1; continue; }
        let need = min_dur - dur;

        // 1. unapred
        let fwd_room = match entries.get(i + 1) {
            Some(next) => next.start_ms.saturating_sub(entries[i].end_ms + min_gap),
            None => need, // poslednji titl: nema ograničenja posle
        };
        let fwd = fwd_room.min(need);
        // 2. unazad
        let back_room = if i > 0 {
            entries[i].start_ms.saturating_sub(entries[i - 1].end_ms + min_gap)
        } else {
            entries[i].start_ms
        };
        let back = back_room.min(need - fwd).min(MAX_LEAD_IN_MS);
        if fwd + back >= need {
            entries[i].end_ms += fwd;
            entries[i].start_ms -= back;
            out.extended += 1;
            i += 1;
            continue;
        }

        // 3. spajanje — sa kraćim susedom, samo ako tekst staje
        let join = |a: &str, b: &str| -> Option<String> {
            // Drugi titl počinje replikom ("- ..."), a prvi nema crticu → to su dva
            // govornika; i prvi dobija crticu, kao u svakom dijalogu.
            let is_dash = |l: &str| l.trim_start().starts_with(['-', '–', '—']);
            let a = if b.lines().next().is_some_and(is_dash) && !a.lines().any(is_dash) {
                format!("- {}", a.trim_start())
            } else {
                a.to_string()
            };
            let combined = a.lines().chain(b.lines()).collect::<Vec<_>>().join(" ");
            let text = rebalance_to_two_lines(&combined, max_chars);
            let ok = text.lines().count() <= 2 && text.lines().all(|l| visible_char_len(l) <= max_chars);
            ok.then_some(text)
        };
        let with_next = entries.get(i + 1)
            .filter(|n| !is_invalid_timestamp(n))
            .and_then(|n| join(&entries[i].text, &n.text));
        if let Some(text) = with_next {
            entries[i].text = text;
            entries[i].end_ms = entries[i + 1].end_ms;
            entries.remove(i + 1);
            out.merged += 1;
            continue; // ponovo proveri spojeni titl
        }
        let with_prev = (i > 0 && !is_invalid_timestamp(&entries[i - 1]))
            .then(|| join(&entries[i - 1].text, &entries[i].text))
            .flatten();
        if let Some(text) = with_prev {
            entries[i - 1].text = text;
            entries[i - 1].end_ms = entries[i].end_ms;
            entries.remove(i);
            out.merged += 1;
            continue;
        }
        out.unfixable += 1;
        i += 1;
    }
    for (k, e) in entries.iter_mut().enumerate() {
        e.index = k as u32 + 1;
    }
    out
}

/// Razmak najbliži sredini teksta (mereno u znakovima), bez ograničenja dužine.
/// Vraća BAJT-indeks razmaka.
pub fn space_nearest_middle(text: &str) -> Option<usize> {
    let mid = char_len(text) / 2;
    let mut best = None;
    let mut best_dist = usize::MAX;
    for (char_idx, (byte_idx, ch)) in text.char_indices().enumerate() {
        if ch == ' ' {
            let dist = char_idx.abs_diff(mid);
            if dist < best_dist {
                best_dist = dist;
                best = Some(byte_idx);
            }
        }
    }
    best
}

#[cfg(test)]
mod char_len_tests {
    use super::*;

    #[test]
    fn counts_serbian_letters_as_one_char() {
        // Primeri iz stvarnog titla: ranije 43 i 45 "znakova" (bajtova) → lažne greške.
        assert_eq!(char_len("...posebno za vaše prvo noćno dežurstvo."), 40);
        assert_eq!(char_len("Kada izađeš, pobrini se da pozoveš pandure"), 42);
        assert_eq!(char_len("Ђорђе"), 5);
        assert_eq!(char_len("…"), 1);
    }

    #[test]
    fn balanced_split_uses_chars_and_returns_byte_index() {
        let text = "Kada izađeš, pobrini se da pozoveš pandure i javiš mi";
        let i = best_balanced_split(text, 42).expect("split");
        let (a, b) = (&text[..i], &text[i + 1..]);
        assert!(char_len(a) <= 42 && char_len(b) <= 42);
        assert_eq!(format!("{} {}", a, b), text);
        // "š š" = 3 znaka (5 bajtova): sa limitom 1 po polovini prelom postoji
        // samo ako se broje znakovi (bajtovski bi polovine bile po 2).
        assert_eq!(best_balanced_split("š š", 1), Some("š".len()));
    }

    #[test]
    fn middle_split_is_char_based() {
        let text = "ššššš ččččč žžžžž";
        let i = space_nearest_middle(text).expect("split");
        // Sredina u znakovima = 8 → razmak na znaku 5 ili 11; oba su na distanci 3,
        // uzima se prvi. Sečenje po bajt-indeksu mora biti validno.
        assert_eq!(&text[..i], "ššššš");
    }
}

#[cfg(test)]
mod encoding_tests {
    use super::*;

    /// ~4 KB čistog ASCII-ja, pa tek onda naša slova (ranije → pogrešno UTF-8).
    fn srt_with_late_text(late: &str) -> String {
        let mut s = String::new();
        for i in 1..60 {
            s.push_str(&format!(
                "{i}\r\n00:00:{:02},000 --> 00:00:{:02},500\r\nHello there friend number {i}\r\n\r\n",
                i % 60,
                i % 60
            ));
        }
        s.push_str(&format!("99\r\n00:01:00,000 --> 00:01:02,000\r\n{late}\r\n"));
        s
    }

    fn detect(enc: &'static encoding_rs::Encoding, text: &str) -> String {
        let (bytes, _, _) = enc.encode(text);
        detect_subtitle_encoding(&bytes).encoding
    }

    #[test]
    fn cp1250_late_non_ascii() {
        let s = srt_with_late_text("Šta ćeš, đače? Čekaj žabu.");
        assert_eq!(detect(encoding_rs::WINDOWS_1250, &s), "WINDOWS-1250");
    }

    #[test]
    fn cp1251_cyrillic() {
        let s = srt_with_late_text("Шта ћеш, ђаче? Чекај жабу. Љубав и њива, џеп.");
        assert_eq!(detect(encoding_rs::WINDOWS_1251, &s), "WINDOWS-1251");
    }

    #[test]
    fn cp1250_short() {
        assert_eq!(detect(encoding_rs::WINDOWS_1250, "Šta ćeš?"), "WINDOWS-1250");
        assert_eq!(detect(encoding_rs::WINDOWS_1250, "Gde je đak? Čovek."), "WINDOWS-1250");
    }

    #[test]
    fn iso_8859_2_with_s_and_z() {
        assert_eq!(detect(encoding_rs::ISO_8859_2, "Šta je žaba? Šuma."), "ISO-8859-2");
    }

    #[test]
    fn utf8_and_ascii() {
        let s = srt_with_late_text("Šta ćeš, đače?");
        assert_eq!(detect_subtitle_encoding(s.as_bytes()).encoding, "UTF-8");
        assert_eq!(detect_subtitle_encoding(b"1\n00:00:01,000 --> 00:00:02,000\nHi\n").encoding, "UTF-8");
    }

    #[test]
    fn utf16_bom_decodes() {
        let mut bytes = vec![0xFF, 0xFE];
        for u in "Šta ćeš".encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        let det = detect_subtitle_encoding(&bytes);
        assert_eq!(decode_bytes(&bytes, &det.encoding).unwrap(), "Šta ćeš");
    }
}

#[cfg(test)]
mod parser_tests {
    use super::*;

    #[test]
    fn srt_time_variants() {
        assert_eq!(parse_srt_time("00:00:01,500"), Some(1500));
        assert_eq!(parse_srt_time("00:00:01.500"), Some(1500));
        assert_eq!(parse_srt_time("01:02:03"), Some(3_723_000));
        assert_eq!(parse_srt_time(" 00:00:01,5 "), Some(1005));
        assert_eq!(parse_srt_time("00:01,500"), None);
        assert_eq!(parse_srt_time("aa:00:01,500"), None);
    }

    #[test]
    fn srt_tolerant_structure() {
        let s = "1\r\n00:00:01.000-->00:00:02.000 X1:10 X2:20 Y1:1 Y2:2\r\nPrvi\r\n\r\n\
                 2\r\n00:00:03,000 --> 00:00:04,000\r\nDrugi\r\n3\r\n00:00:05,000 --> 00:00:06,000\r\nTreći\r\n1984\r\n\r\n\
                 00:00:07,000 --> 00:00:08,000\r\nBez indeksa\r\n";
        let e = parse_srt(s);
        assert_eq!(e.len(), 4, "{e:?}");
        assert_eq!((e[0].start_ms, e[0].end_ms, e[0].text.as_str()), (1000, 2000, "Prvi"));
        assert_eq!(e[1].text, "Drugi");
        assert_eq!(e[2].text, "Treći\n1984");
        assert_eq!((e[3].index, e[3].text.as_str()), (4, "Bez indeksa"));
    }

    #[test]
    fn sec_ms_no_panic() {
        assert_eq!(parse_sec_ms("05."), Some((5, 0)));
        assert_eq!(parse_sec_ms("05.1é"), None);
        assert_eq!(parse_sec_ms("05.1"), Some((5, 100)));
        assert_eq!(parse_sec_ms("05.10"), Some((5, 100)));
        assert_eq!(parse_sec_ms("05.1234"), Some((5, 123)));
        assert_eq!(parse_vtt_time("00:05."), Some(5000));
    }
}

#[cfg(test)]
mod serialize_tests {
    use super::*;

    fn sample() -> Vec<SubtitleEntry> {
        vec![
            SubtitleEntry { index: 1, start_ms: 1_000, end_ms: 2_500, text: "<i>Prvi</i> red\nDrugi, red".into() },
            SubtitleEntry { index: 2, start_ms: 3_723_450, end_ms: 3_725_000, text: "Šta ćeš?".into() },
        ]
    }

    #[test]
    fn roundtrip_all_formats() {
        let e = sample();
        let srt = parse_srt(&serialize_subtitles(&e, "srt", 25.0));
        let vtt = parse_vtt(&serialize_subtitles(&e, "vtt", 25.0));
        let ass = parse_ass(&serialize_subtitles(&e, "ass", 25.0));
        let ssa = parse_ass(&serialize_subtitles(&e, "ssa", 25.0));
        let sub = parse_sub(&serialize_subtitles(&e, "sub", 23.976));
        for (name, got) in [("srt", &srt), ("vtt", &vtt), ("ass", &ass), ("ssa", &ssa), ("sub", &sub)] {
            assert_eq!(got.len(), 2, "{name}: {got:?}");
            for (a, b) in e.iter().zip(got.iter()) {
                let tol = if name == "sub" { 42 } else { 0 };
                assert!(a.start_ms.abs_diff(b.start_ms) <= tol && a.end_ms.abs_diff(b.end_ms) <= tol, "{name}: {a:?} vs {b:?}");
                assert_eq!(strip_html_tags(&b.text), strip_html_tags(&a.text), "{name}");
            }
        }
        assert_eq!(vtt[0].text, "<i>Prvi</i> red\nDrugi, red");
    }

    #[test]
    fn line_endings() {
        assert_eq!(apply_line_ending("a\nb\n", "CRLF"), "a\r\nb\r\n");
        assert_eq!(apply_line_ending("a\nb\n", "CR"), "a\rb\r");
        assert_eq!(apply_line_ending("a\nb\n", "LF"), "a\nb\n");
    }

    #[test]
    fn strip_except() {
        assert_eq!(strip_tags_except("<font color=\"red\"><i>x</i></font>", &["i"]), "<i>x</i>");
    }
}

#[cfg(test)]
mod write_atomic_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn tmpdir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("gsub-wa-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn leftovers(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir).unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .filter(|n| n.ends_with(".tmp"))
            .collect()
    }

    #[test]
    fn creates_and_replaces_keeping_permissions() {
        let d = tmpdir("replace");
        let f = d.join("a.srt");
        write_atomic(&f, b"one").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"one");
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o640)).unwrap();
        write_atomic(&f, b"two").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"two");
        assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o640);
        assert!(leftovers(&d).is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn follows_symlink() {
        let d = tmpdir("link");
        let real = d.join("real.srt");
        let link = d.join("link.srt");
        std::fs::write(&real, b"old").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write_atomic(&link, b"new").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read(&real).unwrap(), b"new");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn falls_back_when_dir_not_writable() {
        let d = tmpdir("ro");
        let f = d.join("a.srt");
        std::fs::write(&f, b"old").unwrap();
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o555)).unwrap();
        let r = write_atomic(&f, b"new");
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
        r.unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"new");
        std::fs::remove_dir_all(&d).unwrap();
    }
}

#[cfg(test)]
mod piecewise_sync_tests {
    use super::*;

    fn entry(start: u64, end: u64) -> SubtitleEntry {
        SubtitleEntry { index: 0, start_ms: start, end_ms: end, text: String::new() }
    }

    fn pt(idx: usize, original: u64, target: u64) -> SyncPoint {
        SyncPoint { subtitle_index: idx, original_ms: original, target_ms: target }
    }

    #[test]
    fn anchors_land_exactly_on_targets() {
        let mut e = vec![entry(10_000, 12_000), entry(50_000, 52_000), entry(100_000, 102_000)];
        // points given out of order — must be sorted internally
        apply_piecewise_sync(&mut e, &[pt(2, 100_000, 104_170), pt(0, 10_000, 11_333)]);
        assert_eq!(e[0].start_ms, 11_333);
        assert_eq!(e[2].start_ms, 104_170);
        // in between: linear interpolation (rounded, not truncated)
        let expected = 11_333.0 + (40_000.0 / 90_000.0) * (104_170.0 - 11_333.0);
        assert_eq!(e[1].start_ms, (expected as f64).round() as u64);
    }

    #[test]
    fn outside_points_is_pure_shift() {
        let mut e = vec![entry(1_000, 2_000), entry(200_000, 201_000)];
        apply_piecewise_sync(&mut e, &[pt(0, 10_000, 12_000), pt(1, 100_000, 99_000)]);
        assert_eq!((e[0].start_ms, e[0].end_ms), (3_000, 4_000));
        assert_eq!((e[1].start_ms, e[1].end_ms), (199_000, 200_000));
    }
}

#[cfg(test)]
mod qc_tests {
    use super::*;

    fn e(start: u64, end: u64, text: &str) -> SubtitleEntry {
        SubtitleEntry { index: 0, start_ms: start, end_ms: end, text: text.to_string() }
    }

    #[test]
    fn overlap_flags_marks_short_gaps_and_overlaps() {
        let v = vec![e(0, 2000, "a"), e(2002, 4000, "b"), e(5000, 6000, "c"), e(5900, 7000, "d"), e(9000, 9500, "e")];
        assert_eq!(overlap_flags(&v, 80), vec![true, true, false, true, false]
            .iter().enumerate().map(|(i, &f)| f || i == 2).collect::<Vec<_>>());
    }

    #[test]
    fn fix_overlaps_cuts_previous_end_and_keeps_long_subs() {
        // 6 s titl sa razmakom 2 ms: ranije bi bio skraćen na 4 s
        let mut v = vec![e(0, 6000, "a"), e(6002, 8000, "b")];
        assert_eq!(fix_overlaps(&mut v, 80, 1000), 1);
        assert_eq!((v[0].start_ms, v[0].end_ms), (0, 5922));
        assert_eq!(v[1].start_ms, 6002);
    }

    #[test]
    fn fix_overlaps_moves_next_start_when_previous_would_be_too_short() {
        // prethodni ima tačno 1000 ms → ne sme da se skraćuje; pomera se sledeći
        let mut v = vec![e(0, 1000, "a"), e(1002, 4000, "b")];
        fix_overlaps(&mut v, 80, 1000);
        assert_eq!(v[0].end_ms, 1000);
        assert_eq!(v[1].start_ms, 1080);
        // prethodni 1040 ms: daje 40, sledeći ostatak 38
        let mut v = vec![e(0, 1040, "a"), e(1042, 4000, "b")];
        fix_overlaps(&mut v, 80, 1000);
        assert_eq!((v[0].end_ms, v[1].start_ms), (1000, 1080));
        // pravi overlap
        let mut v = vec![e(0, 3000, "a"), e(2500, 5000, "b")];
        fix_overlaps(&mut v, 80, 1000);
        assert_eq!((v[0].end_ms, v[1].start_ms), (2420, 2500));
        assert!(overlap_flags(&v, 80).iter().all(|f| !f));
    }

    #[test]
    fn fix_min_duration_extends_both_ways_before_merging() {
        // 700 ms, 200 ms mesta napred (posle 80 ms razmaka), 300 ms nazad
        let mut v = vec![e(0, 1000, "a"), e(1380, 2080, "kratak"), e(2360, 4000, "c")];
        let r = fix_min_duration(&mut v, 1000, 80, 45);
        assert_eq!(r, MinDurFix { extended: 1, merged: 0, unfixable: 0 });
        assert_eq!((v[1].start_ms, v[1].end_ms), (1280, 2280));
        assert!(v[1].start_ms >= v[0].end_ms + 80 && v[1].end_ms + 80 <= v[2].start_ms);
        // unazad najviše MAX_LEAD_IN_MS, iako ima mesta: 600 ms titl, 0 mesta napred,
        // 2 s mesta nazad → ne produžava (treba 400 > 250), spaja kratak tekst
        let mut v = vec![e(0, 1000, "a"), e(3080, 3680, "b"), e(3760, 6000, "c")];
        fix_min_duration(&mut v, 1000, 80, 42);
        assert_eq!(v[1].start_ms, 3080);
    }

    #[test]
    fn fix_min_duration_merges_only_when_text_fits() {
        // nema mesta; spajanje staje u 2 reda
        let mut v = vec![e(0, 2000, "Dobro jutro."), e(2080, 2600, "Zdravo."), e(2680, 5000, "Kako si?")];
        let r = fix_min_duration(&mut v, 1000, 80, 45);
        assert_eq!(r.merged, 1);
        assert_eq!(v.len(), 2);
        assert_eq!((v[1].start_ms, v[1].end_ms), (2080, 5000));
        assert_eq!(v[1].text, "Zdravo. Kako si?");
        // nema mesta, a spojeni tekst ne staje → ostaje kako jeste
        let long = "Ovo je jedan prilično dugačak red teksta\nkoji već ima dva puna reda titla";
        let mut v = vec![e(0, 2000, long), e(2080, 2600, "Kratak titl koji ne može da stane uz ostale"), e(2680, 5000, long)];
        let r = fix_min_duration(&mut v, 1000, 80, 45);
        assert_eq!(r, MinDurFix { extended: 0, merged: 0, unfixable: 1 });
        assert_eq!(v.len(), 3);
    }

    #[test]
    fn dialogue_splits_before_dash() {
        let t = "Radiš to svako jutro. -Um je mišić, Votsone.";
        let pos = best_balanced_split(t, 45).unwrap();
        assert_eq!(&t[pos + 1..], "-Um je mišić, Votsone.");
        assert_eq!(rebalance_to_two_lines("Kratko.", 42), "Kratko.");
        // dve replike u jednom redu → dva reda, i kad staje u jedan
        assert_eq!(rebalance_to_two_lines("Kako ide? - Dobro, fino, odlično.", 42),
            "Kako ide?\n- Dobro, fino, odlično.");
        assert_eq!(rebalance_to_two_lines("- Majk. - Izvinite.", 42), "- Majk.\n- Izvinite.");
        // crtica usred rečenice nije nova replika
        assert_eq!(rebalance_to_two_lines("Ono što je - bitno.", 42), "Ono što je - bitno.");
    }

    #[test]
    fn visible_length_ignores_tags() {
        assert_eq!(visible_char_len("<i>Zdravo</i>"), 6);
        assert_eq!(visible_char_len("{\\i1}Zdravo{\\i0}"), 6);
        assert_eq!(visible_char_len("<font color=\"#ff0000\">Ćao</font>"), 3);
        assert_eq!(visible_char_len("a < b"), 5);
    }
}

/// Ručna provera QC-a na pravom titlu:
/// `GSUB_QC_FILE=/put/do.srt cargo test real_file_qc_report -- --ignored --nocapture`
#[cfg(test)]
mod qc_real_file {
    use super::*;

    fn report(tag: &str, v: &[SubtitleEntry]) {
        let ov = overlap_flags(v, MIN_GAP_MS).iter().filter(|&&f| f).count();
        let short = v.iter().filter(|e| e.end_ms.saturating_sub(e.start_ms) < 1000).count();
        let long = v.iter().filter(|e| e.end_ms.saturating_sub(e.start_ms) > 8000).count();
        let chars = v.iter().filter(|e| e.text.lines().any(|l| visible_char_len(l) > 42)).count();
        let lines = v.iter().filter(|e| e.text.lines().count() > 2).count();
        println!("{tag:>22}: {} subs, overlap/gap {ov}, min-dur {short}, max-dur {long}, chars {chars}, lines {lines}", v.len());
    }

    #[test]
    #[ignore]
    fn real_file_qc_report() {
        let path = std::env::var("GSUB_QC_FILE").expect("GSUB_QC_FILE");
        let data = std::fs::read(&path).unwrap();
        let enc = detect_subtitle_encoding(&data).encoding;
        let text = decode_bytes(&data, &enc).unwrap();
        let mut v = parse_srt(&text);
        let orig = v.clone();
        report("original", &v);
        let n = fix_overlaps(&mut v, MIN_GAP_MS, 1000);
        report(&format!("fix overlaps ({n})"), &v);
        let lost: u64 = orig.iter().zip(&v).map(|(a, b)| (a.end_ms - a.start_ms).saturating_sub(b.end_ms - b.start_ms)).max().unwrap_or(0);
        println!("{:>22}  max time lost on one sub: {lost} ms", "");
        let before_min = v.clone();
        let r = fix_min_duration(&mut v, 1000, MIN_GAP_MS, 42);
        let shifts: Vec<u64> = v.iter().filter_map(|e| {
            before_min.iter()
                .filter(|b| b.text == e.text && b.start_ms > e.start_ms && b.start_ms - e.start_ms < 1000)
                .map(|b| b.start_ms - e.start_ms).min()
        }).collect();
        println!("{:>22}  starts moved earlier: {:?} ms", "", shifts);
        report(&format!("fix min-dur {:?}", (r.extended, r.merged, r.unfixable)), &v);
        if std::env::var("GSUB_QC_VERBOSE").is_ok() {
            for e in &v {
                if !orig.iter().any(|o| o.text == e.text) {
                    println!("  merged #{} {}: {}", e.index, format_srt_time(e.start_ms), e.text.replace('\n', " | "));
                }
            }
        }
    }
}
