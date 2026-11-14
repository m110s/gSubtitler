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
            return result.max(0.0) as u64;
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

/// Find the global offset (in ms) that best aligns subtitle start times with
/// VAD segment start times using cross-correlation.
///
/// Algorithm:
///   1. Coarse scan: -300 s … +300 s in 500 ms steps
///   2. Fine scan: top-3 coarse peaks, ±5 s around each in 50 ms steps
///   3. Ultra-fine: ±500 ms around best fine hit in 10 ms steps
///
/// Returns `(offset_ms, match_ratio)` where `match_ratio` ∈ [0.0, 1.0]
/// is the fraction of subtitles that land within `tolerance_ms` of a VAD start.
pub fn find_best_offset(
    sub_starts: &[u64],
    vad_starts: &[u64],
    tolerance_ms: f64,
) -> Option<(i64, f64)> {
    if sub_starts.is_empty() || vad_starts.is_empty() {
        return None;
    }

    let mut sorted_vad: Vec<f64> = vad_starts.iter().map(|&v| v as f64).collect();
    sorted_vad.sort_by(|a, b| a.partial_cmp(b).unwrap());

    let sub_f: Vec<f64> = sub_starts.iter().map(|&s| s as f64).collect();

    let count_matches = |offset: f64| -> usize {
        sub_f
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

    // Coarse: -300s..+300s, step 500ms — collect top 3 peaks
    let mut coarse_results: Vec<(i64, usize)> = Vec::new();

    for step in (-300_000i64..=300_000).step_by(500) {
        let c = count_matches(step as f64);
        coarse_results.push((step, c));
    }
    coarse_results.sort_by(|a, b| b.1.cmp(&a.1));

    // Take top 3 non-overlapping peaks (at least 5s apart)
    let mut top_peaks: Vec<i64> = Vec::new();
    for &(offset, _) in &coarse_results {
        if top_peaks.iter().all(|&p| (p - offset).abs() > 5000) {
            top_peaks.push(offset);
            if top_peaks.len() >= 3 {
                break;
            }
        }
    }

    // Fine: ±5s around each top peak, step 50ms
    let mut best_offset: i64 = 0;
    let mut best_count: usize = 0;

    for &peak in &top_peaks {
        for step in ((peak - 5000)..=(peak + 5000)).step_by(50) {
            let c = count_matches(step as f64);
            if c > best_count {
                best_count = c;
                best_offset = step;
            }
        }
    }

    // Ultra-fine: ±500ms around best, step 10ms
    for step in ((best_offset - 500)..=(best_offset + 500)).step_by(10) {
        let c = count_matches(step as f64);
        if c > best_count {
            best_count = c;
            best_offset = step;
        }
    }

    let ratio = best_count as f64 / sub_starts.len() as f64;
    Some((best_offset, ratio))
}

/// Standard FPS conversion ratios to try when detecting framerate mismatch.
const FPS_PAIRS: &[(f64, f64, &str)] = &[
    (23.976, 25.0,   "23.976→25"),
    (25.0,   23.976, "25→23.976"),
    (24.0,   25.0,   "24→25"),
    (25.0,   24.0,   "25→24"),
    (23.976, 24.0,   "23.976→24"),
    (24.0,   23.976, "24→23.976"),
    (25.0,   29.97,  "25→29.97"),
    (29.97,  25.0,   "29.97→25"),
];

/// Result of auto-sync with FPS correction.
#[derive(Debug, Clone)]
pub struct FpsSyncResult {
    pub offset_ms: i64,
    pub scale: f64,
    pub fps_label: String,
    pub match_ratio: f64,
}

/// Find the best (offset, scale) combination across standard FPS conversions.
/// For each FPS pair, scales all subtitle times then runs offset search.
/// Returns the best result, or None if no improvement over pure offset.
pub fn find_best_fps_sync(
    sub_starts: &[u64],
    vad_starts: &[u64],
    tolerance_ms: f64,
) -> Option<FpsSyncResult> {
    if sub_starts.is_empty() || vad_starts.is_empty() {
        return None;
    }

    let mut best: Option<FpsSyncResult> = None;

    for &(from_fps, to_fps, label) in FPS_PAIRS {
        let scale = to_fps / from_fps;
        // Scale subtitle times
        let scaled: Vec<u64> = sub_starts
            .iter()
            .map(|&t| (t as f64 * scale) as u64)
            .collect();

        if let Some((offset, ratio)) = find_best_offset(&scaled, vad_starts, tolerance_ms) {
            if best.as_ref().map_or(true, |b| ratio > b.match_ratio) {
                best = Some(FpsSyncResult {
                    offset_ms: offset,
                    scale,
                    fps_label: label.to_string(),
                    match_ratio: ratio,
                });
            }
        }
    }

    best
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


/// Detect piecewise offsets by dividing subtitles into adaptive segments.
///
/// Key insight: FPS scale is a GLOBAL property of the file (film doesn't change framerate
/// mid-way). What CAN change per-segment is the OFFSET (ad breaks removed, scenes cut).
///
/// The caller provides the best global result (scale + offset) as baseline.
/// Piecewise only searches for per-segment offset variations in a narrow window
/// around that baseline, using the same global scale.
///
/// This prevents segments from finding noise peaks in a huge search space.
pub fn find_piecewise_sync(
    sub_starts: &[u64],
    vad_starts: &[u64],
    baseline_offset_ms: i64,
    baseline_scale: f64,
    baseline_fps_label: &str,
    baseline_match: f64,
    tolerance_ms: f64,
) -> Option<PiecewiseResult> {
    // Need at least 100 subs to meaningfully split
    if sub_starts.len() < 100 {
        return None;
    }

    // Don't attempt piecewise if global match is too low — not enough signal
    if baseline_match < 0.25 {
        return None;
    }

    let mut sorted_vad: Vec<f64> = vad_starts.iter().map(|&v| v as f64).collect();
    sorted_vad.sort_by(|a, b| a.partial_cmp(b).unwrap());

    if sorted_vad.len() < 50 {
        return None;
    }

    // Apply global scale to all subtitle times (same scale for all segments)
    let scaled_subs: Vec<f64> = sub_starts.iter().map(|&s| s as f64 * baseline_scale).collect();

    // Max 4 segments, min 50 subs per segment
    let min_per_segment = 50;
    let num_chunks = (sub_starts.len() / min_per_segment).max(2).min(4);
    let chunk_size = sub_starts.len() / num_chunks;

    // Narrow search: ±30s around global baseline offset
    let search_min = baseline_offset_ms - 30_000;
    let search_max = baseline_offset_ms + 30_000;

    let mut raw_segments: Vec<PiecewiseSegment> = Vec::new();

    for i in 0..num_chunks {
        let start_idx = i * chunk_size;
        let end_idx = if i == num_chunks - 1 { sub_starts.len() } else { (i + 1) * chunk_size };

        let chunk = &scaled_subs[start_idx..end_idx];
        let (offset, ratio) = narrow_offset_search(
            chunk, &sorted_vad, tolerance_ms, search_min, search_max,
        );

        raw_segments.push(PiecewiseSegment {
            sub_start_idx: start_idx,
            sub_end_idx: end_idx,
            offset_ms: offset,
            scale: baseline_scale,
            fps_label: baseline_fps_label.to_string(),
            match_ratio: ratio,
        });
    }

    // Merge adjacent segments with similar offset (within 1s)
    let mut merged: Vec<PiecewiseSegment> = Vec::new();
    for seg in &raw_segments {
        if let Some(last) = merged.last_mut() {
            if (last.offset_ms - seg.offset_ms).abs() <= 1000 {
                let n1 = (last.sub_end_idx - last.sub_start_idx) as f64;
                let n2 = (seg.sub_end_idx - seg.sub_start_idx) as f64;
                let total = n1 + n2;
                last.offset_ms =
                    ((last.offset_ms as f64 * n1 + seg.offset_ms as f64 * n2) / total) as i64;
                last.match_ratio =
                    (last.match_ratio * n1 + seg.match_ratio * n2) / total;
                last.sub_end_idx = seg.sub_end_idx;
                continue;
            }
        }
        merged.push(seg.clone());
    }

    // Only useful if we found actual discontinuities
    let num_disc = if merged.len() > 1 { merged.len() - 1 } else { 0 };
    if num_disc == 0 {
        return None; // all segments have similar offset → global is fine
    }

    // Overall weighted match ratio
    let total_subs = sub_starts.len() as f64;
    let overall_ratio = merged
        .iter()
        .map(|s| s.match_ratio * (s.sub_end_idx - s.sub_start_idx) as f64)
        .sum::<f64>()
        / total_subs;

    // Piecewise must actually improve over global baseline
    if overall_ratio <= baseline_match + 0.02 {
        return None;
    }

    Some(PiecewiseResult {
        segments: merged,
        match_ratio: overall_ratio,
        num_discontinuities: num_disc,
    })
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
        for entry in entries[seg.sub_start_idx..seg.sub_end_idx].iter_mut() {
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

/// Najbolja tačka preloma u 2 reda: razmak takav da obe polovine imaju
/// ≤ `max_chars` znakova, a razlika u dužini je najmanja.
/// Vraća BAJT-indeks razmaka (za sečenje `&text[..i]` / `&text[i + 1..]`).
pub fn best_balanced_split(text: &str, max_chars: usize) -> Option<usize> {
    let total = char_len(text);
    let mut best = None;
    let mut best_diff = usize::MAX;
    for (char_idx, (byte_idx, ch)) in text.char_indices().enumerate() {
        if ch == ' ' {
            let l1 = char_idx;
            let l2 = total - char_idx - 1;
            let diff = l1.abs_diff(l2);
            if l1 <= max_chars && l2 <= max_chars && diff < best_diff {
                best_diff = diff;
                best = Some(byte_idx);
            }
        }
    }
    best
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
