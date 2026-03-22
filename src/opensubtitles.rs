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

    let resp = ureq::get(&url)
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

/// Login to OpenSubtitles. Returns bearer token.
pub fn login(api_key: &str, username: &str, password: &str) -> Result<String> {
    if api_key.is_empty() {
        return Err(anyhow!("OpenSubtitles API key not set."));
    }

    let url = format!("{}/login", BASE_URL);
    let body = serde_json::json!({
        "username": username,
        "password": password,
    });

    app_log!("[OpenSub] POST /login for user: {}", username);

    let resp = ureq::post(&url)
        .set("Api-Key", api_key)
        .set("User-Agent", USER_AGENT)
        .set("Content-Type", "application/json")
        .send_json(body)
        .map_err(|e| anyhow!("Login failed: {}", e))?;

    let json: serde_json::Value = resp.into_json()
        .map_err(|e| anyhow!("Failed to parse login response: {}", e))?;

    json.get("token")
        .and_then(|t| t.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| anyhow!("No token in login response"))
}

/// Download a subtitle file. Returns the file content as string.
pub fn download(api_key: &str, token: &str, file_id: i64) -> Result<(String, String)> {
    let url = format!("{}/download", BASE_URL);
    let body = serde_json::json!({
        "file_id": file_id,
    });

    app_log!("[OpenSub] POST /download file_id={}", file_id);

    let mut req = ureq::post(&url)
        .set("Api-Key", api_key)
        .set("User-Agent", USER_AGENT)
        .set("Content-Type", "application/json");

    // Add auth token if available (not required for "Under dev" API keys)
    if !token.is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", token));
    }

    let resp = req.send_json(body)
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
    let content = ureq::get(link)
        .call()
        .map_err(|e| anyhow!("Failed to fetch subtitle file: {}", e))?
        .into_string()
        .map_err(|e| anyhow!("Failed to read subtitle content: {}", e))?;

    Ok((content, file_name))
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

    Some(SubtitleResult {
        file_id,
        language,
        release,
        format,
        download_count,
        hearing_impaired,
        fps,
        from_trusted,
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
