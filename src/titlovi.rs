use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::time::{SystemTime, UNIX_EPOCH};

const API_BASE: &str = "https://kodi.titlovi.com/api/subtitles";
const DOWNLOAD_BASE: &str = "https://titlovi.com/download/";
const USER_AGENT: &str = "gsubtitler v0.1.0";

// ── Data types ─────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TitloviResult {
    pub id: i64,
    pub media_type: i64, // 1=Movie, 2=TV
    pub title: String,
    pub language: String,
    pub release: String,
    pub season: i64,
    pub episode: i64,
    pub download_count: i64,
    pub rating: f64,
    pub year: i64,
}

#[derive(Debug, Clone, Deserialize)]
struct TokenResponse {
    #[serde(rename = "Token")]
    token: String,
    #[serde(rename = "UserId")]
    user_id: i64,
    #[serde(rename = "ExpirationDate")]
    expiration_date: String,
}

#[derive(Debug, Clone, Deserialize)]
struct SubtitleItem {
    #[serde(rename = "Id")]
    id: i64,
    #[serde(rename = "Type")]
    media_type: i64,
    #[serde(rename = "Title")]
    title: String,
    #[serde(rename = "Lang")]
    language: String,
    #[serde(rename = "Release")]
    release: Option<String>,
    #[serde(rename = "Season")]
    season: Option<i64>,
    #[serde(rename = "Episode")]
    episode: Option<i64>,
    #[serde(rename = "DownloadCount")]
    download_count: Option<i64>,
    #[serde(rename = "Rating")]
    rating: Option<f64>,
    #[serde(rename = "Year")]
    year: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
struct SearchResponse {
    #[serde(rename = "SubtitleResults")]
    subtitle_results: Option<Vec<SubtitleItem>>,
    #[serde(rename = "PagesAvailable")]
    pages_available: Option<i64>,
    #[serde(rename = "ResultsFound")]
    results_found: Option<i64>,
}

// ── Auth ───────────────────────────────────────────────────────

/// Login and return (token, user_id, expires_unix_ts).
pub fn login(username: &str, password: &str) -> Result<(String, i64, i64)> {
    if username.is_empty() || password.is_empty() {
        return Err(anyhow!("Username and password required"));
    }

    let url = format!(
        "{}/gettoken?username={}&password={}&json=True",
        API_BASE,
        urlencod(username),
        urlencod(password)
    );

    app_log!("[Titlovi] POST /gettoken user={}", username);

    let resp = ureq::post(&url)
        .set("User-Agent", USER_AGENT)
        .set("Content-Length", "0")
        .send_bytes(b"")
        .map_err(|e| anyhow!("Titlovi login failed: {}", e))?;

    let body: TokenResponse = resp
        .into_json()
        .map_err(|e| anyhow!("Failed to parse login response: {}", e))?;

    let expires_ts = parse_expiration_date(&body.expiration_date);
    app_log!("[Titlovi] Login OK, userId={}", body.user_id);

    Ok((body.token, body.user_id, expires_ts))
}

/// Returns (token, user_id) — re-logs in if stored token is expired.
pub fn get_valid_token() -> Result<(String, i64)> {
    let settings = crate::settings::SETTINGS.lock().unwrap();
    let token = settings.titlovi_token.clone();
    let expires = settings.titlovi_token_expires;
    let user_id = settings.titlovi_user_id;
    let username = settings.titlovi_username.clone();
    let password = settings.titlovi_password.clone();
    drop(settings);

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;

    if !token.is_empty() && expires > now + 60 {
        return Ok((token, user_id));
    }

    app_log!("[Titlovi] Token expired or missing, re-logging in");
    let (new_token, new_user_id, new_expires) = login(&username, &password)?;

    if let Ok(mut s) = crate::settings::SETTINGS.lock() {
        s.titlovi_token = new_token.clone();
        s.titlovi_user_id = new_user_id;
        s.titlovi_token_expires = new_expires;
        s.save();
    }

    Ok((new_token, new_user_id))
}

// ── Search ─────────────────────────────────────────────────────

pub struct SearchParams {
    pub query: String,
    pub languages: String, // e.g. "Srpski|Hrvatski|Engleski"
    pub season: Option<u32>,
    pub episode: Option<u32>,
}

pub fn search(params: &SearchParams) -> Result<Vec<TitloviResult>> {
    let (token, user_id) = get_valid_token()?;

    app_log!("[Titlovi] GET /search query={}", params.query);

    let base_url = {
        let mut url = format!(
            "{}/search?query={}&token={}&userid={}&json=True",
            API_BASE,
            urlencod(&params.query),
            urlencod(&token),
            user_id
        );
        if let Some(s) = params.season {
            url.push_str(&format!("&season={}", s));
        }
        if let Some(e) = params.episode {
            url.push_str(&format!("&episode={}", e));
        }
        url
    };

    let mut all_results: Vec<TitloviResult> = Vec::new();
    let mut seen_ids: std::collections::HashSet<i64> = std::collections::HashSet::new();
    let mut page = 1i64;

    loop {
        let url = format!("{}&pg={}", base_url, page);
        let resp = ureq::get(&url)
            .set("User-Agent", USER_AGENT)
            .call()
            .map_err(|e| anyhow!("Titlovi search failed: {}", e))?;

        let body: SearchResponse = resp
            .into_json()
            .map_err(|e| anyhow!("Failed to parse search response: {}", e))?;

        let total_pages = body.pages_available.unwrap_or(1);
        let results_found = body.results_found.unwrap_or(0);
        let items = body.subtitle_results.unwrap_or_default();
        let count = items.len();

        for item in items {
            if !seen_ids.insert(item.id) {
                continue;
            }
            all_results.push(TitloviResult {
                id: item.id,
                media_type: item.media_type,
                title: item.title,
                language: item.language,
                release: item.release.unwrap_or_default(),
                season: item.season.unwrap_or(0),
                episode: item.episode.unwrap_or(0),
                download_count: item.download_count.unwrap_or(0),
                rating: item.rating.unwrap_or(0.0),
                year: item.year.unwrap_or(0),
            });
        }

        app_log!("[Titlovi] pg={}/{}: {} items (total found={})",
                 page, total_pages, count, results_found);

        if page >= total_pages || count == 0 {
            break;
        }
        page += 1;
    }

    // Client-side language filter — API's `lang` parameter is broken/ignored.
    if !params.languages.is_empty() {
        let allowed: std::collections::HashSet<String> = params.languages
            .split('|')
            .map(|s| normalize_lang(s.trim()))
            .filter(|s| !s.is_empty())
            .collect();
        let before = all_results.len();
        all_results.retain(|r| allowed.contains(&normalize_lang(&r.language)));
        app_log!("[Titlovi] Language filter: {} -> {} (allowed={:?})",
                 before, all_results.len(), allowed);
    }

    app_log!("[Titlovi] Total results: {}", all_results.len());
    for r in &all_results {
        app_log!("[Titlovi]   id={} lang={:?} release={:?}", r.id, r.language, r.release);
    }
    Ok(all_results)
}

// ── Download ───────────────────────────────────────────────────

/// Download subtitle ZIP. Returns list of (filename, content_bytes).
pub fn download_zip(result: &TitloviResult) -> Result<Vec<(String, Vec<u8>)>> {
    let url = format!(
        "{}?type={}&mediaid={}",
        DOWNLOAD_BASE, result.media_type, result.id
    );

    app_log!("[Titlovi] GET /download mediaid={}", result.id);

    let resp = ureq::get(&url)
        .set("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| anyhow!("Titlovi download failed: {}", e))?;

    let mut zip_bytes: Vec<u8> = Vec::new();
    resp.into_reader()
        .read_to_end(&mut zip_bytes)
        .map_err(|e| anyhow!("Failed to read ZIP content: {}", e))?;

    extract_zip(&zip_bytes)
}

/// Extract subtitle files from ZIP bytes. Returns (filename, bytes) for each .srt/.ass/.ssa/.vtt
pub fn extract_zip(zip_bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let cursor = std::io::Cursor::new(zip_bytes);
    let mut archive =
        zip::ZipArchive::new(cursor).map_err(|e| anyhow!("Failed to open ZIP: {}", e))?;

    let sub_exts = ["srt", "ass", "ssa", "vtt", "sub"];
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();

    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .map_err(|e| anyhow!("Failed to read ZIP entry: {}", e))?;

        let name = file.name().to_string();
        let ext = std::path::Path::new(&name)
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();

        if !sub_exts.contains(&ext.as_str()) {
            continue;
        }

        // Strip directory prefix — keep only filename
        let filename = std::path::Path::new(&name)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();

        let mut content: Vec<u8> = Vec::new();
        file.read_to_end(&mut content)
            .map_err(|e| anyhow!("Failed to read ZIP file entry: {}", e))?;

        files.push((filename, content));
    }

    if files.is_empty() {
        return Err(anyhow!("No subtitle files found in ZIP"));
    }

    Ok(files)
}

// ── ZIP content analysis ───────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub enum ZipContents {
    /// Single file — just load it
    Single,
    /// Multiple files, same episode (different encodings) — show picker
    MultiEncoding,
    /// Multiple episodes, one file each — extract all
    SeasonPack,
    /// Multiple episodes, multiple encodings each — show variant picker
    SeasonPackMultiEncoding,
}

#[derive(Debug, Clone)]
pub struct ZipEntry {
    pub filename: String,
    pub bytes: Vec<u8>,
    /// Detected episode key, e.g. "S01E03" or "" for movies/singles
    pub episode_key: String,
    /// Detected encoding variant label, e.g. "latin", "cyrillic", "utf8" or ""
    pub variant: String,
    /// Pre-selected by auto-detection
    pub selected: bool,
}

pub fn analyze_zip_entries(files: Vec<(String, Vec<u8>)>) -> (ZipContents, Vec<ZipEntry>) {
    let re_ep =
        regex::Regex::new(r"(?i)[sS](\d{1,2})[eE](\d{1,2})").unwrap_or_else(|_| unreachable!());

    let mut entries: Vec<ZipEntry> = files
        .into_iter()
        .map(|(filename, bytes)| {
            let episode_key = re_ep
                .captures(&filename)
                .map(|c| {
                    format!(
                        "S{:02}E{:02}",
                        c[1].parse::<u32>().unwrap_or(0),
                        c[2].parse::<u32>().unwrap_or(0)
                    )
                })
                .unwrap_or_default();

            let variant = detect_variant(&filename);

            ZipEntry {
                filename,
                bytes,
                episode_key,
                variant,
                selected: false,
            }
        })
        .collect();

    if entries.len() == 1 {
        entries[0].selected = true;
        return (ZipContents::Single, entries);
    }

    let unique_episodes: std::collections::HashSet<&str> =
        entries.iter().map(|e| e.episode_key.as_str()).collect();
    let unique_variants: std::collections::HashSet<&str> =
        entries.iter().map(|e| e.variant.as_str()).collect();

    let is_season_pack = unique_episodes.len() > 1 || unique_episodes.iter().any(|e| !e.is_empty());
    let has_multi_encoding = unique_variants.len() > 1;

    let kind = match (is_season_pack, has_multi_encoding) {
        (false, _) => ZipContents::MultiEncoding,
        (true, false) => ZipContents::SeasonPack,
        (true, true) => ZipContents::SeasonPackMultiEncoding,
    };

    // Auto-select: prefer latin variant, or first if no variants detected
    let preferred = preferred_variant(&entries);
    for entry in &mut entries {
        entry.selected = match kind {
            ZipContents::Single => true,
            ZipContents::MultiEncoding => entry.variant == preferred || preferred.is_empty(),
            ZipContents::SeasonPack => true,
            ZipContents::SeasonPackMultiEncoding => entry.variant == preferred,
        };
    }

    (kind, entries)
}

fn detect_variant(filename: &str) -> String {
    let lower = filename.to_lowercase();
    if lower.contains("cyr") || lower.contains("cir") || lower.contains("lat1251")
        || lower.contains("1251") || lower.contains("ciril")
    {
        "cyrillic".to_string()
    } else if lower.contains("lat") || lower.contains("1250") || lower.contains("latin") {
        "latin".to_string()
    } else if lower.contains("utf") || lower.contains("unicode") {
        "utf8".to_string()
    } else {
        String::new()
    }
}

fn preferred_variant(entries: &[ZipEntry]) -> String {
    // Prefer latin, then utf8, then cyrillic, then whatever
    for pref in &["latin", "utf8", "cyrillic"] {
        if entries.iter().any(|e| &e.variant == pref) {
            return pref.to_string();
        }
    }
    entries.first().map(|e| e.variant.clone()).unwrap_or_default()
}

// ── Query cleanup ──────────────────────────────────────────────

/// Strip technical tags from a video filename to get a clean search query.
/// "Frozen II (2019) (2160p BluRay x265 Tigole)" → "Frozen II 2019"
pub fn clean_query(raw: &str) -> String {
    let cut_re = regex::Regex::new(
        r"(?i)(19|20)\d{2}[^\w]*(19|20)\d{2}|1080[ip]|720[ip]|2160[ip]|4k|uhd|bluray|blu-ray|bdrip|webrip|web-?dl|hdtv|dvdrip|x264|x265|hevc|avc|h\.?264|h\.?265|hdr10?\+?|dv|dolby|atmos|aac|ac3|dts|remux|proper|repack|extended|theatrical|directors\.?cut|tigole|yify|rarbg|ettv|fgt|\d+bit"
    ).unwrap();

    let cut_pos = cut_re.find(raw).map(|m| m.start()).unwrap_or(raw.len());
    let title_part = &raw[..cut_pos];

    let year_re = regex::Regex::new(r"(19|20)\d{2}").unwrap();
    let year = year_re.find(raw).map(|m| m.as_str().to_string());

    let cleaned = title_part
        .trim_end_matches(|c: char| !c.is_alphanumeric())
        .replace(['(', ')', '[', ']', '.', '_'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    if let Some(yr) = year {
        if !cleaned.contains(&yr) {
            return format!("{} {}", cleaned, yr);
        }
    }
    cleaned
}

/// Detect S##E## in a query/filename and return (show_name, season, episode).
/// Show name = everything BEFORE the S##E## marker (the episode title after it is dropped).
/// "Game of Thrones S01E01 Winter Is Coming" → ("Game of Thrones", Some(1), Some(1))
/// "Frozen II 2019" → ("Frozen II 2019", None, None)
pub fn parse_series(query: &str) -> (String, Option<u32>, Option<u32>) {
    let re = regex::Regex::new(r"(?i)\bS(\d{1,2})E(\d{1,3})\b").unwrap();
    if let Some(caps) = re.captures(query) {
        let season = caps[1].parse::<u32>().ok();
        let episode = caps[2].parse::<u32>().ok();
        let m = caps.get(0).unwrap();
        let show = query[..m.start()].trim()
            .split_whitespace().collect::<Vec<_>>().join(" ");
        return (show, season, episode);
    }
    (query.to_string(), None, None)
}

// ── Helpers ────────────────────────────────────────────────────

fn parse_expiration_date(date_str: &str) -> i64 {
    // Format from API: "/Date(1234567890000)/" or ISO string
    if let Some(start) = date_str.find("(") {
        if let Some(end) = date_str.find(")") {
            let ms_str = &date_str[start + 1..end];
            if let Ok(ms) = ms_str.parse::<i64>() {
                return ms / 1000;
            }
        }
    }
    // Fallback: assume 7 days
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
        + 7 * 24 * 3600
}

/// Normalize Titlovi language names to canonical lowercase key.
/// Handles API inconsistency: "Engleski" (user) vs "English" (API response).
fn normalize_lang(s: &str) -> String {
    match s.trim().to_lowercase().as_str() {
        "engleski" | "english" | "en" | "eng" => "english".to_string(),
        "srpski" | "serbian" | "sr" | "srp" => "srpski".to_string(),
        "cirilica" | "ćirilica" | "cyrillic" | "cyr" | "cir" => "cirilica".to_string(),
        "hrvatski" | "croatian" | "hr" | "hrv" => "hrvatski".to_string(),
        "bosanski" | "bosnian" | "bs" | "bos" => "bosanski".to_string(),
        "crnogorski" | "montenegrin" | "me" => "crnogorski".to_string(),
        "slovenski" | "slovenian" | "sl" | "slv" => "slovenski".to_string(),
        "makedonski" | "macedonian" | "mk" | "mkd" => "makedonski".to_string(),
        other => other.to_string(),
    }
}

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
