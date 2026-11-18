use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::io::{Read, Seek, SeekFrom};

// ── API constants ──────────────────────────────────────────────
const BASE_URL: &str = "https://api.opensubtitles.com/api/v1";
const USER_AGENT: &str = "gsubtitler v0.1.0";
const HASH_BLOCK_SIZE: u64 = 65536; // 64 KB

// ── Data types ─────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleResult {
    pub file_id: i64,
    pub language: String,
    pub release: String,
    pub format: String,
    pub download_count: i64,
    pub hearing_impaired: bool,
    pub fps: f64,
    pub from_trusted: bool,
    pub feature_title: String, // movie title or show title (parent_title for episodes)
    pub feature_year: i64,
}

#[derive(Debug, Clone)]
pub struct SearchParams {
    pub query: String,
    pub moviehash: String,
    pub languages: String,
}

// ── OpenSubtitles hash ─────────────────────────────────────────

/// Compute OpenSubtitles hash for a video file.
/// Algorithm: sum of u64 LE chunks from first 64KB + last 64KB + file size.
pub fn compute_hash(path: &str) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let file_size = file.metadata()?.len();

    if file_size < HASH_BLOCK_SIZE * 2 {
        return Err(anyhow!("File too small for OpenSubtitles hash"));
    }

    let mut hash: u64 = file_size;
    let mut buf = [0u8; 8];

    // First 64 KB
    for _ in 0..(HASH_BLOCK_SIZE / 8) {
        file.read_exact(&mut buf)?;
        hash = hash.wrapping_add(u64::from_le_bytes(buf));
    }

    // Last 64 KB
    file.seek(SeekFrom::End(-(HASH_BLOCK_SIZE as i64)))?;
    for _ in 0..(HASH_BLOCK_SIZE / 8) {
        file.read_exact(&mut buf)?;
        hash = hash.wrapping_add(u64::from_le_bytes(buf));
    }

    Ok(format!("{:016x}", hash))
}

// ── API client ─────────────────────────────────────────────────

/// Search OpenSubtitles. Returns list of results.
/// Requires API key. Searches by hash first (most accurate), falls back to query.
pub fn search(api_key: &str, params: &SearchParams) -> Result<Vec<SubtitleResult>> {
    if api_key.is_empty() {
        return Err(anyhow!("OpenSubtitles API key not set. Add it in Preferences."));
    }

    let mut url = format!("{}/subtitles?", BASE_URL);

    if !params.moviehash.is_empty() {
        url.push_str(&format!("moviehash={}&", params.moviehash));
    }
    if !params.query.is_empty() {
        url.push_str(&format!("query={}&", urlencod(&params.query)));
    }
    if !params.languages.is_empty() {
        url.push_str(&format!("languages={}&", params.languages));
    }

    // Remove trailing & or ?
    let url = url.trim_end_matches(&['&', '?']).to_string();

    app_log!("[OpenSub] GET {}", url);

    let resp = crate::http::agent().get(&url)
        .set("Api-Key", api_key)
        .set("User-Agent", USER_AGENT)
        .set("Content-Type", "application/json")
        .call()
        .map_err(|e| anyhow!("OpenSubtitles search failed: {}", e))?;

    let body: serde_json::Value = resp.into_json()
        .map_err(|e| anyhow!("Failed to parse response: {}", e))?;

    let data = body.get("data")
        .and_then(|d| d.as_array())
        .ok_or_else(|| anyhow!("No 'data' array in response"))?;

    let mut results = Vec::new();
    for item in data {
        if let Some(result) = parse_subtitle_result(item) {
            results.push(result);
        }
    }

    app_log!("[OpenSub] Found {} results", results.len());
    Ok(results)
}

/// Download a subtitle file. Returns the file content as string.
pub fn download(api_key: &str, file_id: i64) -> Result<(String, String)> {
    let url = format!("{}/download", BASE_URL);
    let body = serde_json::json!({
        "file_id": file_id,
    });

    app_log!("[OpenSub] POST /download file_id={}", file_id);

    let resp = crate::http::agent().post(&url)
        .set("Api-Key", api_key)
        .set("User-Agent", USER_AGENT)
        .set("Content-Type", "application/json")
        .send_json(body)
        .map_err(|e| anyhow!("Download request failed: {}", e))?;

    let json: serde_json::Value = resp.into_json()
        .map_err(|e| anyhow!("Failed to parse download response: {}", e))?;

    let link = json.get("link")
        .and_then(|l| l.as_str())
        .ok_or_else(|| anyhow!("No download link in response"))?;

    let file_name = json.get("file_name")
        .and_then(|f| f.as_str())
        .unwrap_or("subtitle.srt")
        .to_string();

    app_log!("[OpenSub] Downloading from: {}", link);

    // Fetch the actual subtitle file
    let content = crate::http::agent().get(link)
        .call()
        .map_err(|e| anyhow!("Failed to fetch subtitle file: {}", e))?
        .into_string()
        .map_err(|e| anyhow!("Failed to read subtitle content: {}", e))?;

    Ok((content, file_name))
}

// ── Filtering & sorting ────────────────────────────────────────

/// Drop results whose feature title doesn't reasonably match the search query.
/// Uses cleaned-query token overlap + year proximity.
pub fn filter_by_title(mut results: Vec<SubtitleResult>, query: &str) -> Vec<SubtitleResult> {
    if query.is_empty() {
        return results;
    }
    // Strip technical tags and S##E## markers from query.
    let cleaned = crate::titlovi::clean_query(query);
    let re_se = regex::Regex::new(r"(?i)\bS\d{1,2}E\d{1,3}\b").unwrap();
    let cleaned = re_se.replace_all(&cleaned, "").to_string();

    let stopwords = ["the", "a", "an", "of", "and", "or", "to", "in", "on"];
    let lower = cleaned.to_lowercase();
    let mut q_tokens: Vec<String> = Vec::new();
    let mut q_year: Option<i64> = None;
    for tok in lower.split(|c: char| !c.is_alphanumeric()) {
        if tok.is_empty() {
            continue;
        }
        if let Ok(y) = tok.parse::<i64>() {
            if (1900..=2100).contains(&y) {
                q_year = Some(y);
                continue;
            }
        }
        if tok.len() < 3 {
            continue;
        }
        if stopwords.contains(&tok) {
            continue;
        }
        q_tokens.push(tok.to_string());
    }

    if q_tokens.is_empty() && q_year.is_none() {
        return results;
    }

    let before = results.len();
    results.retain(|r| {
        if let Some(qy) = q_year {
            if r.feature_year > 0 && (r.feature_year - qy).abs() > 1 {
                return false;
            }
        }
        if q_tokens.is_empty() {
            return true;
        }
        let target = format!("{} {}", r.feature_title, r.release).to_lowercase();
        q_tokens.iter().all(|qt| target.contains(qt.as_str()))
    });
    app_log!("[OpenSub] Title filter: {} -> {} (tokens={:?} year={:?})",
             before, results.len(), q_tokens, q_year);
    results
}

/// Group results by language according to user's preferred first language.
/// Stable sort — preserves API order within each language group.
pub fn sort_results(results: &mut Vec<SubtitleResult>) {
    let s = crate::settings::SETTINGS.lock().unwrap();
    if !s.opensub_sort_by_lang {
        return;
    }
    let first_lang = s.opensub_first_language.to_lowercase();
    let lang_order: Vec<String> = s.opensubtitles_languages
        .split(',')
        .map(|x| x.trim().to_lowercase())
        .filter(|x| !x.is_empty())
        .collect();
    drop(s);

    let mut lang_rank = std::collections::HashMap::<String, usize>::new();
    if !first_lang.is_empty() {
        lang_rank.insert(first_lang.clone(), 0);
    }
    let mut next = lang_rank.len();
    for l in &lang_order {
        if !lang_rank.contains_key(l) {
            lang_rank.insert(l.clone(), next);
            next += 1;
        }
    }
    let unknown = lang_rank.len();

    results.sort_by(|a, b| {
        let a_rank = *lang_rank.get(&a.language.to_lowercase()).unwrap_or(&unknown);
        let b_rank = *lang_rank.get(&b.language.to_lowercase()).unwrap_or(&unknown);
        a_rank.cmp(&b_rank)
    });
}

/// Returns Pango markup with the language ISO code colored. Theme-aware.
pub fn lang_markup(lang_iso: &str) -> String {
    // Uppercase first — otherwise "&amp;" would become the invalid entity "&AMP;"
    let escaped = glib::markup_escape_text(&lang_iso.to_uppercase()).to_string();
    let dark = adw::StyleManager::default().is_dark();
    let color = match lang_iso.to_lowercase().as_str() {
        "sr" => Some(if dark { "#33d17a" } else { "#1a6e47" }), // green
        "hr" => Some(if dark { "#62a0ea" } else { "#1a5fb4" }), // blue
        "bs" => Some(if dark { "#ff9d3b" } else { "#a83800" }), // orange
        "en" => Some(if dark { "#c061cb" } else { "#5e2d75" }), // purple
        "sl" => Some(if dark { "#5bc8af" } else { "#0e7361" }), // teal
        "mk" | "me" => Some(if dark { "#ed333b" } else { "#a51d2d" }), // red
        _ => None,
    };
    match color {
        Some(c) => format!("<span foreground=\"{}\" weight=\"bold\" size=\"larger\">{}</span>", c, escaped),
        None => escaped,
    }
}

// ── Helpers ────────────────────────────────────────────────────

fn parse_subtitle_result(item: &serde_json::Value) -> Option<SubtitleResult> {
    let attrs = item.get("attributes")?;

    let language = attrs.get("language")
        .and_then(|l| l.as_str())
        .unwrap_or("??")
        .to_string();

    let release = attrs.get("release")
        .and_then(|r| r.as_str())
        .unwrap_or("")
        .to_string();

    let download_count = attrs.get("download_count")
        .and_then(|d| d.as_i64())
        .unwrap_or(0);

    let hearing_impaired = attrs.get("hearing_impaired")
        .and_then(|h| h.as_bool())
        .unwrap_or(false);

    let fps = attrs.get("fps")
        .and_then(|f| f.as_f64())
        .unwrap_or(0.0);

    let from_trusted = attrs.get("from_trusted")
        .and_then(|t| t.as_bool())
        .unwrap_or(false);

    // Get the first file entry for file_id and format
    let files = attrs.get("files")
        .and_then(|f| f.as_array())?;
    let first_file = files.first()?;

    let file_id = first_file.get("file_id")
        .and_then(|f| f.as_i64())?;

    let format = attrs.get("format")
        .and_then(|f| f.as_str())
        .unwrap_or("srt")
        .to_string();

    // Feature title/year: prefer parent_title (TV shows) then title (movies/episodes)
    let feature_details = attrs.get("feature_details");
    let feature_title = feature_details
        .and_then(|fd| {
            fd.get("parent_title")
                .and_then(|t| t.as_str())
                .or_else(|| fd.get("title").and_then(|t| t.as_str()))
                .or_else(|| fd.get("movie_name").and_then(|t| t.as_str()))
        })
        .unwrap_or("")
        .to_string();
    let feature_year = feature_details
        .and_then(|fd| fd.get("year"))
        .and_then(|y| y.as_i64())
        .unwrap_or(0);

    Some(SubtitleResult {
        file_id,
        language,
        release,
        format,
        download_count,
        hearing_impaired,
        fps,
        from_trusted,
        feature_title,
        feature_year,
    })
}

/// Simple URL encoding for query parameter.
fn urlencod(s: &str) -> String {
    let mut result = String::new();
    for c in s.chars() {
        match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => result.push(c),
            ' ' => result.push('+'),
            _ => {
                for b in c.to_string().as_bytes() {
                    result.push_str(&format!("%{:02X}", b));
                }
            }
        }
    }
    result
}
