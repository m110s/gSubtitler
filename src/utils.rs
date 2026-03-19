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
///   2. Fine scan: ±2 s around best coarse hit in 50 ms steps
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
                // Check nearest neighbours (before and after insertion point)
                (idx > 0 && (sorted_vad[idx - 1] - shifted).abs() < tolerance_ms)
                    || (idx < sorted_vad.len()
                        && (sorted_vad[idx] - shifted).abs() < tolerance_ms)
            })
            .count()
    };

    // Coarse: -300 s .. +300 s, step 500 ms
    let mut best_offset: i64 = 0;
    let mut best_count: usize = 0;

    for step in (-300_000i64..=300_000).step_by(500) {
        let c = count_matches(step as f64);
        if c > best_count {
            best_count = c;
            best_offset = step;
        }
    }

    // Fine: ±2 s around coarse peak, step 50 ms
    for step in ((best_offset - 2000)..=(best_offset + 2000)).step_by(50) {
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
