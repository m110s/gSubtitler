// Utility functions for gSubtitler

use chardet::{charset2encoding, detect as chardet_detect};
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

/// Split "SS.mmm" into (seconds, milliseconds)
fn parse_sec_ms(s: &str) -> Option<(u64, u64)> {
    if let Some(dot) = s.find('.') {
        let sec: u64 = s[..dot].parse().ok()?;
        let frac = &s[dot + 1..];
        // Normalise to 3 digits
        let ms: u64 = match frac.len() {
            1 => frac.parse::<u64>().ok()? * 100,
            2 => frac.parse::<u64>().ok()? * 10,
            _ => frac[..3].parse().ok()?,
        };
        Some((sec, ms))
    } else {
        let sec: u64 = s.parse().ok()?;
        Some((sec, 0))
    }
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

/// Detect encoding of subtitle data using BOM + Chardet + BytePattern + ValidityTest + consensus
pub fn detect_subtitle_encoding(data: &[u8]) -> EncodingDetectionResult {
    if data.is_empty() {
        return EncodingDetectionResult {
            encoding: "UTF-8".to_string(),
            method: "Default for empty file".to_string(),
            confidence: 1.0,
            votes: Vec::new(),
        };
    }

    // Algorithm 1: BOM (immediate return, highest priority)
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

    let mut votes = Vec::new();

    // Algorithm 2: Chardet (on first 2KB)
    let sample_2kb = &data[..data.len().min(2048)];
    if let Some(vote) = detect_with_chardet(sample_2kb) {
        votes.push(vote);
    }

    // Algorithm 3: Byte pattern analysis (on first 1KB)
    let sample_1kb = &data[..data.len().min(1024)];
    if let Some(vote) = detect_with_byte_patterns(sample_1kb) {
        votes.push(vote);
    }

    // Algorithm 4: Validity test (on first 512B)
    let sample_512 = &data[..data.len().min(512)];
    if let Some(vote) = detect_with_validity_test(sample_512) {
        votes.push(vote);
    }

    let initial_result = determine_consensus(votes);

    // Failsafe: if low confidence and more data available, retry with larger samples
    if initial_result.confidence < 0.7 && data.len() > 2048 {
        let sample_4kb = &data[..data.len().min(4096)];
        let mut extended_votes = Vec::new();

        if let Some(vote) = detect_with_chardet(sample_4kb) {
            extended_votes.push(vote);
        }
        if let Some(vote) = detect_with_byte_patterns_extended(sample_4kb) {
            extended_votes.push(vote);
        }

        let extended_result = determine_consensus(extended_votes);
        if extended_result.confidence > initial_result.confidence {
            return extended_result;
        }
    }

    initial_result
}

fn detect_bom(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 2 {
        return None;
    }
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

fn detect_with_chardet(bytes: &[u8]) -> Option<EncodingVote> {
    let (charset, confidence, _language) = chardet_detect(bytes);
    let encoding = match charset.to_lowercase().as_str() {
        "windows-1250" | "cp1250" => "cp1250",
        "windows-1251" | "cp1251" => "cp1251",
        "iso-8859-1" | "latin1" => "iso8859-1",
        "utf-8" => "utf-8",
        "ascii" => "utf-8",
        _ => charset2encoding(&charset),
    };
    Some(EncodingVote {
        algorithm: "Chardet",
        encoding: encoding.to_string(),
        confidence,
    })
}

fn detect_with_byte_patterns(bytes: &[u8]) -> Option<EncodingVote> {
    let mut cp1250_score: i32 = 0;
    let mut cp1251_score: i32 = 0;
    let mut latin1_score: i32 = 0;
    let mut utf8_score: i32 = 0;
    let mut utf8_sequences: i32 = 0;
    let mut invalid_utf8: i32 = 0;

    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        match byte {
            0x00..=0x7F => {
                utf8_score += 1;
                cp1250_score += 1;
                cp1251_score += 1;
                latin1_score += 1;
            }
            0x9A => cp1250_score += 15, // š
            0x9E => cp1250_score += 15, // ž
            0xF0 => cp1250_score += 15, // đ
            0xE6 => cp1250_score += 12, // ć
            0xE8 => cp1250_score += 12, // č
            0xF2 => cp1251_score += 15,
            0xF8 => cp1251_score += 15,
            0xFB => cp1251_score += 15,
            0xF7 => cp1251_score += 15,
            0xE4 => cp1251_score += 12,
            0xE0 => cp1251_score += 12,
            0xC1 | 0xC9 | 0xCD | 0xD3 | 0xDA | 0xDD => latin1_score += 8,
            0xC0..=0xDF => {
                if i + 1 < bytes.len() && (0x80..=0xBF).contains(&bytes[i + 1]) {
                    utf8_sequences += 1;
                    utf8_score += 20;
                    i += 1;
                } else {
                    invalid_utf8 += 1;
                    latin1_score += 3;
                }
            }
            0xE0..=0xEF => {
                if i + 2 < bytes.len()
                    && (0x80..=0xBF).contains(&bytes[i + 1])
                    && (0x80..=0xBF).contains(&bytes[i + 2])
                {
                    utf8_sequences += 1;
                    utf8_score += 25;
                    i += 2;
                } else {
                    invalid_utf8 += 1;
                    latin1_score += 3;
                }
            }
            0xF0..=0xF7 => {
                if i + 3 < bytes.len()
                    && (0x80..=0xBF).contains(&bytes[i + 1])
                    && (0x80..=0xBF).contains(&bytes[i + 2])
                    && (0x80..=0xBF).contains(&bytes[i + 3])
                {
                    utf8_sequences += 1;
                    utf8_score += 30;
                    i += 3;
                } else {
                    invalid_utf8 += 1;
                    latin1_score += 3;
                }
            }
            _ => {
                latin1_score += 2;
                cp1250_score += 1;
                cp1251_score += 1;
            }
        }
        i += 1;
    }

    if invalid_utf8 > 0 {
        utf8_score = utf8_score.saturating_sub(invalid_utf8 * 10);
    }
    if utf8_sequences > 5 {
        utf8_score += utf8_sequences * 5;
    }

    let max_score = cp1250_score.max(cp1251_score).max(latin1_score).max(utf8_score);
    if max_score <= 0 {
        return None;
    }

    let (encoding, score) = if utf8_score == max_score {
        ("utf-8", utf8_score)
    } else if cp1250_score == max_score {
        ("cp1250", cp1250_score)
    } else if cp1251_score == max_score {
        ("cp1251", cp1251_score)
    } else {
        ("iso8859-1", latin1_score)
    };

    let total_significant = bytes.iter().filter(|&&b| b > 0x7F).count().max(1);
    let confidence = (score as f32 / (total_significant * 5) as f32).min(1.0);

    Some(EncodingVote {
        algorithm: "BytePattern",
        encoding: encoding.to_string(),
        confidence,
    })
}

fn detect_with_byte_patterns_extended(bytes: &[u8]) -> Option<EncodingVote> {
    // Same as detect_with_byte_patterns but labeled as Extended for failsafe pass
    let result = detect_with_byte_patterns(bytes)?;
    Some(EncodingVote {
        algorithm: "BytePattern-Extended",
        ..result
    })
}

fn detect_with_validity_test(bytes: &[u8]) -> Option<EncodingVote> {
    let mut utf8_valid_chars = 0i32;
    let mut utf8_invalid = 0i32;
    let mut total_chars = 0i32;
    let mut non_ascii = 0i32;

    let mut i = 0;
    while i < bytes.len() {
        total_chars += 1;
        match bytes[i] {
            0x00..=0x7F => {
                utf8_valid_chars += 1;
                i += 1;
            }
            0xC0..=0xDF => {
                non_ascii += 1;
                if i + 1 < bytes.len() && (0x80..=0xBF).contains(&bytes[i + 1]) {
                    utf8_valid_chars += 1;
                    i += 2;
                } else {
                    utf8_invalid += 1;
                    i += 1;
                }
            }
            0xE0..=0xEF => {
                non_ascii += 1;
                if i + 2 < bytes.len()
                    && (0x80..=0xBF).contains(&bytes[i + 1])
                    && (0x80..=0xBF).contains(&bytes[i + 2])
                {
                    utf8_valid_chars += 1;
                    i += 3;
                } else {
                    utf8_invalid += 1;
                    i += 1;
                }
            }
            0xF0..=0xF7 => {
                non_ascii += 1;
                if i + 3 < bytes.len()
                    && (0x80..=0xBF).contains(&bytes[i + 1])
                    && (0x80..=0xBF).contains(&bytes[i + 2])
                    && (0x80..=0xBF).contains(&bytes[i + 3])
                {
                    utf8_valid_chars += 1;
                    i += 4;
                } else {
                    utf8_invalid += 1;
                    i += 1;
                }
            }
            _ => {
                non_ascii += 1;
                i += 1;
            }
        }
    }

    if total_chars == 0 {
        return None;
    }

    let multibyte = utf8_valid_chars - (total_chars - non_ascii);

    if multibyte > 0 && utf8_invalid == 0 {
        let confidence = if multibyte > 10 {
            0.95
        } else if multibyte > 3 {
            0.80
        } else {
            0.60
        };
        return Some(EncodingVote {
            algorithm: "ValidityTest",
            encoding: "utf-8".to_string(),
            confidence,
        });
    }

    let cp1250_indicators = bytes
        .iter()
        .filter(|&&b| matches!(b, 0x9A | 0x9E | 0xF0 | 0xE6 | 0xE8))
        .count();
    let cp1251_indicators = bytes
        .iter()
        .filter(|&&b| matches!(b, 0xF2 | 0xF8 | 0xFB | 0xF7))
        .count();

    if cp1250_indicators > cp1251_indicators && cp1250_indicators > 0 {
        let confidence =
            (cp1250_indicators as f32 / non_ascii.max(1) as f32 * 0.8).min(0.85);
        return Some(EncodingVote {
            algorithm: "ValidityTest",
            encoding: "cp1250".to_string(),
            confidence,
        });
    }

    if cp1251_indicators > 0 {
        let confidence =
            (cp1251_indicators as f32 / non_ascii.max(1) as f32 * 0.8).min(0.85);
        return Some(EncodingVote {
            algorithm: "ValidityTest",
            encoding: "cp1251".to_string(),
            confidence,
        });
    }

    None
}

fn determine_consensus(votes: Vec<EncodingVote>) -> EncodingDetectionResult {
    if votes.is_empty() {
        return EncodingDetectionResult {
            encoding: "UTF-8".to_string(),
            method: "Fallback (no detection possible)".to_string(),
            confidence: 0.0,
            votes,
        };
    }

    let mut weighted: std::collections::HashMap<String, f32> = std::collections::HashMap::new();

    for vote in &votes {
        let weight = match vote.algorithm {
            "BOM" => 1.0,
            "Chardet" => 0.8,
            "BytePattern" | "BytePattern-Extended" => 0.6,
            "ValidityTest" => 0.5,
            _ => 0.4,
        };
        *weighted.entry(vote.encoding.clone()).or_insert(0.0) += vote.confidence * weight;
    }

    let best = weighted
        .iter()
        .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
        .map(|(enc, _)| enc.clone());

    match best {
        Some(raw_encoding) => {
            let normalized = normalize_encoding(&raw_encoding);
            let votes_for_winner = votes.iter().filter(|v| v.encoding == raw_encoding).count();

            let method = if votes_for_winner >= 2 {
                format!("Consensus ({} algorithms)", votes_for_winner)
            } else {
                votes
                    .iter()
                    .find(|v| v.encoding == raw_encoding)
                    .map(|v| format!("{} detection", v.algorithm))
                    .unwrap_or_else(|| "Unknown".to_string())
            };

            let avg_conf: f32 = votes
                .iter()
                .filter(|v| v.encoding == raw_encoding)
                .map(|v| v.confidence)
                .sum::<f32>()
                / votes_for_winner as f32;

            let bonus = if votes_for_winner >= 3 {
                0.2
            } else if votes_for_winner >= 2 {
                0.1
            } else {
                0.0
            };

            // Remap votes encoding names to normalized for display
            let display_votes: Vec<EncodingVote> = votes
                .into_iter()
                .map(|v| EncodingVote {
                    encoding: normalize_encoding(&v.encoding),
                    ..v
                })
                .collect();

            EncodingDetectionResult {
                encoding: normalized,
                method,
                confidence: (avg_conf + bonus).min(1.0),
                votes: display_votes,
            }
        }
        None => EncodingDetectionResult {
            encoding: "UTF-8".to_string(),
            method: "Fallback (no consensus)".to_string(),
            confidence: 0.0,
            votes,
        },
    }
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
