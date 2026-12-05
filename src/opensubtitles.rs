//! OpenSubtitles REST API v1 (api.opensubtitles.com).
//!
//! Search: one request with the video hash (exact matches come first and are
//! flagged `moviehash_match`) + a CLEAN query — show/movie title only, with
//! `season_number`/`episode_number`/`type=episode` for episodes. Previously the
//! raw file name ("Elementary.S01E02.1080p.WEBRip.x265-RARBG") was the query and
//! the episode was not passed, so other episodes and unrelated titles came back.
//!
//! URLs are canonical (parameters alphabetical, lowercase values, sorted
//! language list, '+' for spaces, no default values) — otherwise the API
//! answers every request with a redirect.
//!
//! Results are filtered (requested languages, exact episode, title/year) and
//! ranked: language order from Preferences → hash match → not AI/machine
//! translated → same release source as the video (WEB / HDTV / BluRay / DVD —
//! HDTV subtitles are often off by a few seconds per ad break on WEB rips) → downloads.

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::io::{Read, Seek, SeekFrom};

// ── API constants ──────────────────────────────────────────────
const BASE_URL: &str = "https://api.opensubtitles.com/api/v1";
const USER_AGENT: &str = "gsubtitler v0.1.0";
const HASH_BLOCK_SIZE: u64 = 65536; // 64 KB
/// Pages fetched at most (the API returns ~50–60 results per page).
const MAX_PAGES: u32 = 5;

// ── Data types ─────────────────────────────────────────────────

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SubtitleResult {
    pub file_id: i64,
    pub file_name: String,
    pub language: String,
    pub release: String,
    pub format: String,
    pub download_count: i64,
    pub hearing_impaired: bool,
    pub fps: f64,
    pub from_trusted: bool,
    pub ai_translated: bool,
    pub machine_translated: bool,
    /// The subtitle was uploaded for exactly this video file (OpenSubtitles hash).
    pub hash_match: bool,
    pub feature_title: String, // movie title or show title (parent_title for episodes)
    pub feature_year: i64,
    pub season: Option<u32>,
    pub episode: Option<u32>,
}

/// What to search for, derived from the Title field / video file name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SearchParams {
    /// Clean title: "elementary", "the matrix" (no tags, no S##E##, no year).
    pub query: String,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    /// Release year (movies) — used only for client-side filtering (±1).
    pub year: Option<i64>,
    pub moviehash: String,
    /// Normalized ISO codes in preference order ("sr", "hr", "en").
    pub languages: Vec<String>,
}

impl SearchParams {
    /// Build from the raw Title text (usually the video file name) and the
    /// "Default languages" preference.
    pub fn from_input(raw: &str, moviehash: &str, languages: &str) -> Self {
        let cleaned = crate::titlovi::clean_query(raw);
        let (title, season, episode) = crate::titlovi::parse_series(&cleaned);
        let mut words: Vec<&str> = title.split_whitespace().collect();
        let mut year = None;
        // A trailing year is the release year ("Frozen II 2019"), unless it's the
        // whole title ("1917") or in the future ("Blade Runner 2049").
        if words.len() > 1 {
            if let Some(y) = words.last().and_then(|w| w.parse::<i64>().ok()) {
                if (1900..=current_year() + 1).contains(&y) {
                    year = Some(y);
                    words.pop();
                }
            }
        }
        Self {
            query: words.join(" "),
            season,
            episode: if season.is_some() { episode } else { None },
            year,
            moviehash: moviehash.to_lowercase(),
            languages: normalize_languages(languages),
        }
    }
}

fn current_year() -> i64 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    1970 + (secs / 31_556_952) as i64
}

/// "SR, hr ,en,sr" → ["sr", "hr", "en"] (order kept, duplicates dropped).
pub fn normalize_languages(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in s.split([',', ' ', ';']).map(|x| x.trim().to_lowercase()) {
        if !l.is_empty() && !out.contains(&l) {
            out.push(l);
        }
    }
    out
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

/// Canonical search URL (see module docs).
pub fn build_search_url(p: &SearchParams, page: u32) -> String {
    let mut params: Vec<(&str, String)> = Vec::new();
    if let Some(e) = p.episode {
        params.push(("episode_number", e.to_string()));
    }
    if !p.languages.is_empty() {
        let mut langs = p.languages.clone();
        langs.sort();
        params.push(("languages", langs.join(",")));
    }
    if !p.moviehash.is_empty() {
        params.push(("moviehash", p.moviehash.clone()));
    }
    if page > 1 {
        params.push(("page", page.to_string()));
    }
    if !p.query.is_empty() {
        params.push(("query", urlencod(&p.query.to_lowercase())));
    }
    if let Some(s) = p.season {
        params.push(("season_number", s.to_string()));
        params.push(("type", "episode".to_string()));
    }
    params.sort_by(|a, b| a.0.cmp(b.0));
    let qs: Vec<String> = params.iter().map(|(k, v)| format!("{k}={v}")).collect();
    format!("{}/subtitles?{}", BASE_URL, qs.join("&"))
}

/// Search OpenSubtitles (hash + clean query, up to MAX_PAGES pages).
/// Returns raw results (deduplicated by file_id) — call `filter_results` and
/// `rank_results` afterwards.
pub fn search(api_key: &str, params: &SearchParams) -> Result<Vec<SubtitleResult>> {
    if api_key.is_empty() {
        return Err(anyhow!("OpenSubtitles API key not set. Add it in Preferences."));
    }
    if params.query.is_empty() && params.moviehash.is_empty() {
        return Err(anyhow!("Nothing to search for"));
    }

    let mut results: Vec<SubtitleResult> = Vec::new();
    let mut page = 1u32;
    loop {
        let url = build_search_url(params, page);
        app_log!("[OpenSub] GET {}", url);
        let resp = crate::http::agent()
            .get(&url)
            .set("Api-Key", api_key)
            .set("User-Agent", USER_AGENT)
            .set("Accept", "application/json")
            .call()
            .map_err(|e| anyhow!("OpenSubtitles search failed: {}", api_error(e)))?;
        let body: serde_json::Value =
            resp.into_json().map_err(|e| anyhow!("Failed to parse response: {}", e))?;
        let data = body
            .get("data")
            .and_then(|d| d.as_array())
            .ok_or_else(|| anyhow!("No 'data' array in response"))?;
        for item in data {
            if let Some(r) = parse_subtitle_result(item) {
                if !results.iter().any(|x| x.file_id == r.file_id) {
                    results.push(r);
                }
            }
        }
        let total_pages = body.get("total_pages").and_then(|t| t.as_u64()).unwrap_or(1) as u32;
        if page >= total_pages || page >= MAX_PAGES || data.is_empty() {
            break;
        }
        page += 1;
        // Free tier: 5 requests/second per IP.
        std::thread::sleep(std::time::Duration::from_millis(250));
    }

    app_log!(
        "[OpenSub] Found {} results ({} hash match)",
        results.len(),
        results.iter().filter(|r| r.hash_match).count()
    );
    Ok(results)
}

/// Readable error from a ureq error (status + API "message" when present).
fn api_error(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, resp) => {
            let msg = resp
                .into_json::<serde_json::Value>()
                .ok()
                .and_then(|j| {
                    j.get("message")
                        .or_else(|| j.get("errors").and_then(|e| e.get(0)))
                        .and_then(|m| m.as_str())
                        .map(str::to_string)
                })
                .unwrap_or_default();
            let hint = match code {
                401 | 403 => " (check the API key in Preferences)",
                406 => " (daily download limit reached)",
                429 => " (too many requests — wait a moment)",
                _ => "",
            };
            if msg.is_empty() {
                format!("HTTP {code}{hint}")
            } else {
                format!("HTTP {code}: {}{hint}", msg.trim())
            }
        }
        other => other.to_string(),
    }
}

/// Result of a download.
pub struct Downloaded {
    pub content: String,
    pub file_name: String,
    /// Downloads left today (when the API reports it).
    pub remaining: Option<i64>,
}

/// Download a subtitle file (the API always serves it as UTF-8).
pub fn download(api_key: &str, file_id: i64) -> Result<Downloaded> {
    let url = format!("{}/download", BASE_URL);
    let body = serde_json::json!({ "file_id": file_id });

    app_log!("[OpenSub] POST /download file_id={}", file_id);

    let resp = crate::http::agent()
        .post(&url)
        .set("Api-Key", api_key)
        .set("User-Agent", USER_AGENT)
        .set("Accept", "application/json")
        .send_json(body)
        .map_err(|e| anyhow!("Download request failed: {}", api_error(e)))?;

    let json: serde_json::Value =
        resp.into_json().map_err(|e| anyhow!("Failed to parse download response: {}", e))?;

    let link = json
        .get("link")
        .and_then(|l| l.as_str())
        .ok_or_else(|| {
            let msg = json.get("message").and_then(|m| m.as_str()).unwrap_or("no download link");
            anyhow!("{}", msg)
        })?;
    let file_name = json
        .get("file_name")
        .and_then(|f| f.as_str())
        .unwrap_or("subtitle.srt")
        .to_string();
    let remaining = json.get("remaining").and_then(|r| r.as_i64());
    app_log!(
        "[OpenSub] Downloading {} (remaining today: {:?}) from: {}",
        file_name, remaining, link
    );

    let content = crate::http::agent()
        .get(link)
        .call()
        .map_err(|e| anyhow!("Failed to fetch subtitle file: {}", api_error(e)))?
        .into_string()
        .map_err(|e| anyhow!("Failed to read subtitle content: {}", e))?;

    Ok(Downloaded { content, file_name, remaining })
}

// ── Filtering & ranking ────────────────────────────────────────

/// Drop results that don't belong to the search:
/// - language not among the requested ones,
/// - another episode (when an episode is searched),
/// - (if `by_title`) title tokens or year don't match.
/// Hash matches are kept regardless of title/episode (they were uploaded for this file).
pub fn filter_results(results: Vec<SubtitleResult>, p: &SearchParams, by_title: bool) -> Vec<SubtitleResult> {
    let before = results.len();
    let q_tokens = title_tokens(&p.query);
    let kept: Vec<SubtitleResult> = results
        .into_iter()
        .filter(|r| {
            if !p.languages.is_empty() && !p.languages.iter().any(|l| l.eq_ignore_ascii_case(&r.language)) {
                return false;
            }
            if r.hash_match {
                return true;
            }
            if let (Some(s), Some(rs)) = (p.season, r.season) {
                if s != rs {
                    return false;
                }
            }
            if let (Some(e), Some(re)) = (p.episode, r.episode) {
                if e != re {
                    return false;
                }
            }
            if by_title {
                if let Some(y) = p.year {
                    if r.feature_year > 0 && (r.feature_year - y).abs() > 1 {
                        return false;
                    }
                }
                if !q_tokens.is_empty() {
                    let target = format!("{} {}", r.feature_title, r.release).to_lowercase();
                    let t_tokens = title_tokens(&target);
                    if !q_tokens.iter().all(|q| t_tokens.contains(q)) {
                        return false;
                    }
                }
            }
            true
        })
        .collect();
    app_log!(
        "[OpenSub] Filter: {} -> {} (query={:?} S{:?}E{:?} year={:?} title_filter={})",
        before, kept.len(), p.query, p.season, p.episode, p.year, by_title
    );
    kept
}

/// Lowercase alphanumeric words ≥ 2 chars, without articles/stopwords.
fn title_tokens(s: &str) -> Vec<String> {
    const STOP: &[&str] = &["the", "a", "an", "of", "and", "or", "to", "in", "on"];
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.chars().count() >= 2 && !STOP.contains(t))
        .map(str::to_string)
        .collect()
}

/// Release source family, from a release / file name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Web,
    Hdtv,
    BluRay,
    Dvd,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Web => "WEB",
            Source::Hdtv => "HDTV",
            Source::BluRay => "BluRay",
            Source::Dvd => "DVD",
        }
    }
}

pub fn detect_source(name: &str) -> Option<Source> {
    let lower = name.to_lowercase();
    let tokens: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty()).collect();
    let has = |t: &str| tokens.contains(&t);
    if lower.contains("web-dl") || ["webdl", "webrip", "web", "amzn", "nf", "dsnp", "hmax", "atvp", "hulu"].iter().any(|t| has(t)) {
        Some(Source::Web)
    } else if ["hdtv", "pdtv", "hdtvrip", "dsr", "tvrip"].iter().any(|t| has(t)) {
        Some(Source::Hdtv)
    } else if lower.contains("blu-ray") || ["bluray", "bdrip", "brrip", "bdremux", "bd"].iter().any(|t| has(t)) {
        Some(Source::BluRay)
    } else if ["dvdrip", "dvd", "dvd5", "dvd9", "dvdscr"].iter().any(|t| has(t)) {
        Some(Source::Dvd)
    } else {
        None
    }
}

/// Release group: last "-GROUP" token ("…x265-RARBG" → "rarbg").
fn release_group(name: &str) -> Option<String> {
    let stem = name.rsplit_once('.').filter(|(_, ext)| ext.len() <= 4).map_or(name, |(s, _)| s);
    let g = stem.rsplit_once('-')?.1.trim().to_lowercase();
    (g.len() >= 2 && g.chars().all(|c| c.is_ascii_alphanumeric())).then_some(g)
}

/// How well a subtitle release fits the video file: +2 same source family,
/// +1 same release group, −1 known but different source (e.g. HDTV vs WEB).
pub fn release_score(video_name: &str, release: &str) -> i32 {
    let mut score = 0;
    match (detect_source(video_name), detect_source(release)) {
        (Some(a), Some(b)) if a == b => score += 2,
        (Some(_), Some(_)) => score -= 1,
        _ => {}
    }
    if let (Some(a), Some(b)) = (release_group(video_name), release_group(release)) {
        if a == b {
            score += 1;
        }
    }
    score
}

/// Sort: language (preference order, if `group_by_lang`) → hash match →
/// human translation (an HDTV subtitle can be re-synced, a bad AI translation
/// can't be fixed) → release fit to the video → downloads.
pub fn rank_results(results: &mut [SubtitleResult], p: &SearchParams, video_name: &str, group_by_lang: bool) {
    let lang_rank = |l: &str| {
        if !group_by_lang {
            return 0;
        }
        p.languages
            .iter()
            .position(|x| x.eq_ignore_ascii_case(l))
            .unwrap_or(p.languages.len())
    };
    results.sort_by_key(|r| {
        let rel = if r.release.is_empty() { &r.file_name } else { &r.release };
        (
            lang_rank(&r.language),
            !r.hash_match,
            r.ai_translated || r.machine_translated,
            -release_score(video_name, rel),
            -r.download_count,
        )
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
    let str_of = |v: Option<&serde_json::Value>| v.and_then(|x| x.as_str()).unwrap_or("").to_string();
    // Booleans sometimes come as objects/null in the schema — anything but `true` is false.
    let bool_of = |k: &str| attrs.get(k).and_then(|x| x.as_bool()).unwrap_or(false);
    let num_of = |v: Option<&serde_json::Value>| -> Option<u32> {
        v.and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok())))
            .map(|n| n as u32)
            .filter(|&n| n > 0)
    };

    let first_file = attrs.get("files").and_then(|f| f.as_array())?.first()?;
    let file_id = first_file.get("file_id").and_then(|f| f.as_i64())?;

    let fd = attrs.get("feature_details");
    let feature_title = fd
        .and_then(|fd| {
            fd.get("parent_title")
                .and_then(|t| t.as_str())
                .filter(|t| !t.is_empty())
                .or_else(|| fd.get("title").and_then(|t| t.as_str()))
                .or_else(|| fd.get("movie_name").and_then(|t| t.as_str()))
        })
        .unwrap_or("")
        .to_string();

    Some(SubtitleResult {
        file_id,
        file_name: str_of(first_file.get("file_name")),
        language: {
            let l = str_of(attrs.get("language"));
            if l.is_empty() { "??".to_string() } else { l }
        },
        release: str_of(attrs.get("release")).trim().to_string(),
        format: {
            let f = str_of(attrs.get("format"));
            if f.is_empty() { "srt".to_string() } else { f }
        },
        download_count: attrs.get("download_count").and_then(|d| d.as_i64()).unwrap_or(0),
        hearing_impaired: bool_of("hearing_impaired"),
        fps: attrs.get("fps").and_then(|f| f.as_f64()).unwrap_or(0.0),
        from_trusted: bool_of("from_trusted"),
        ai_translated: bool_of("ai_translated"),
        machine_translated: bool_of("machine_translated"),
        hash_match: bool_of("moviehash_match"),
        feature_title,
        feature_year: fd.and_then(|fd| fd.get("year")).and_then(|y| y.as_i64()).unwrap_or(0),
        season: num_of(fd.and_then(|fd| fd.get("season_number"))),
        episode: num_of(fd.and_then(|fd| fd.get("episode_number"))),
    })
}

/// URL encoding for a query value ('+' for spaces, as the API's canonical form).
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn params_from_episode_file_name() {
        let p = SearchParams::from_input("Elementary.S01E02.1080p.WEBRip.x265-RARBG", "ABCDEF0123456789", "sr, hr,en,SR");
        assert_eq!(p.query, "Elementary");
        assert_eq!((p.season, p.episode, p.year), (Some(1), Some(2), None));
        assert_eq!(p.languages, ["sr", "hr", "en"]);
        assert_eq!(
            build_search_url(&p, 1),
            "https://api.opensubtitles.com/api/v1/subtitles?episode_number=2&languages=en,hr,sr\
             &moviehash=abcdef0123456789&query=elementary&season_number=1&type=episode"
        );
        assert!(build_search_url(&p, 2).contains("&page=2&"));
    }

    #[test]
    fn params_from_movie_file_name() {
        let p = SearchParams::from_input("Frozen.II.2019.1080p.BluRay.x264", "", "sr");
        assert_eq!((p.query.as_str(), p.year, p.season), ("Frozen II", Some(2019), None));
        assert_eq!(
            build_search_url(&p, 1),
            "https://api.opensubtitles.com/api/v1/subtitles?languages=sr&query=frozen+ii"
        );
        // Title that is a year / a future year stays in the title.
        assert_eq!(SearchParams::from_input("1917.2019.1080p", "", "en").query, "1917");
        let br = SearchParams::from_input("Blade.Runner.2049.2017.1080p", "", "en");
        assert_eq!((br.query.as_str(), br.year), ("Blade Runner 2049", Some(2017)));
    }

    fn sub(lang: &str, release: &str, dl: i64) -> SubtitleResult {
        SubtitleResult {
            file_id: dl,
            language: lang.into(),
            release: release.into(),
            download_count: dl,
            feature_title: "Elementary".into(),
            season: Some(1),
            episode: Some(2),
            ..Default::default()
        }
    }

    #[test]
    fn filters_other_episodes_and_languages() {
        let p = SearchParams::from_input("Elementary.S01E02.WEBRip", "", "sr,en");
        let mut other_ep = sub("sr", "Elementary.S01E03.HDTV", 5);
        other_ep.episode = Some(3);
        let mut hash_other = sub("sr", "whatever", 6);
        hash_other.episode = Some(9);
        hash_other.hash_match = true;
        let mut wrong_title = sub("sr", "Sherlock.S01E02", 7);
        wrong_title.feature_title = "Sherlock".into();
        let v = vec![sub("sr", "Elementary.S01E02.HDTV", 1), sub("de", "x", 2), other_ep, hash_other, wrong_title.clone()];
        let kept: Vec<i64> = filter_results(v.clone(), &p, true).iter().map(|r| r.file_id).collect();
        assert_eq!(kept, [1, 6]);
        let kept: Vec<i64> = filter_results(v, &p, false).iter().map(|r| r.file_id).collect();
        assert_eq!(kept, [1, 6, 7]);
    }

    #[test]
    fn ranks_language_then_hash_then_source() {
        let p = SearchParams::from_input("Elementary.S01E02.1080p.WEBRip.x265-RARBG", "", "sr,en");
        let video = "Elementary.S01E02.1080p.WEBRip.x265-RARBG";
        let mut ai = sub("sr", "Elementary.S01E02.WEBRip", 900);
        ai.ai_translated = true;
        let mut hash_en = sub("en", "x", 1);
        hash_en.hash_match = true;
        let mut v = vec![
            sub("en", "Elementary.S01E02.WEB-DL", 500),
            hash_en,
            sub("sr", "Elementary.S01E02.HDTV.x264-LOL", 1000),
            ai,
            sub("sr", "Elementary.S01E02.720p.WEB-DL", 10),
        ];
        rank_results(&mut v, &p, video, true);
        let order: Vec<(&str, i64)> = v.iter().map(|r| (r.language.as_str(), r.download_count)).collect();
        assert_eq!(order, [("sr", 10), ("sr", 1000), ("sr", 900), ("en", 1), ("en", 500)]);
    }

    #[test]
    fn detects_sources_and_groups() {
        assert_eq!(detect_source("Show.S01E01.720p.HDTV.x264-KILLERS"), Some(Source::Hdtv));
        assert_eq!(detect_source("Show.S01E01.1080p.AMZN.WEB-DL.DDP5.1"), Some(Source::Web));
        assert_eq!(detect_source("Movie.2019.BDRip.x264"), Some(Source::BluRay));
        assert_eq!(detect_source("Webster.S01E01"), None);
        assert_eq!(release_group("Show.S01E01.720p.HDTV.x264-KILLERS.srt").as_deref(), Some("killers"));
        assert_eq!(release_score("A.WEBRip.x265-RARBG", "A.WEB-DL-RARBG"), 3);
        assert_eq!(release_score("A.WEBRip", "A.HDTV.x264-LOL"), -1);
    }

    #[test]
    fn parses_api_item() {
        let item: serde_json::Value = serde_json::from_str(
            r#"{"id":"1","type":"subtitle","attributes":{"language":"sr","download_count":42,
            "hearing_impaired":false,"ai_translated":true,"machine_translated":null,"moviehash_match":true,
            "release":" Elementary.S01E02.HDTV ","fps":23.976,"from_trusted":true,
            "feature_details":{"feature_type":"Episode","year":2012,"title":"While You Were Sleeping",
              "parent_title":"Elementary","season_number":1,"episode_number":2},
            "files":[{"file_id":123,"cd_number":1,"file_name":"Elementary.S01E02.srt"}]}}"#,
        )
        .unwrap();
        let r = parse_subtitle_result(&item).unwrap();
        assert_eq!((r.file_id, r.feature_title.as_str(), r.season, r.episode), (123, "Elementary", Some(1), Some(2)));
        assert!(r.ai_translated && r.hash_match && !r.machine_translated);
        assert_eq!(r.release, "Elementary.S01E02.HDTV");
        assert_eq!(r.format, "srt");
    }
}
