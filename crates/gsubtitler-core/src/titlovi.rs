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
    pub date: String, // upload date as returned by API (used as opaque sort key)
}

// Season/episode values seen in the API (2026-12): movies S-1 E-1, episodes
// S1 E2, season packs S1 E0, all-season packs S0 with E0 OR E-1 (Friends).
impl TitloviResult {
    /// Pack of the whole series ("Sve sezone").
    pub fn is_series_pack(&self) -> bool {
        self.season == 0 && self.episode <= 0 && self.media_type != 1
    }

    /// Pack of one season.
    pub fn is_season_pack(&self) -> bool {
        self.season > 0 && self.episode <= 0
    }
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
    #[serde(rename = "Date")]
    date: Option<String>,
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

    let resp = crate::http::agent().post(&url)
        .timeout(crate::http::SEARCH_TIMEOUT)
        .set("User-Agent", USER_AGENT)
        .set("Content-Length", "0")
        .send_bytes(b"")
        .map_err(|e| anyhow!("Titlovi login failed: {}", http_error(e)))?;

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

/// Marks a search request the server rejected because of the token.
#[derive(Debug)]
struct TokenRejected(u16);

impl std::fmt::Display for TokenRejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Titlovi search failed: token rejected (HTTP {})", self.0)
    }
}

impl std::error::Error for TokenRejected {}

pub fn search(params: &SearchParams) -> Result<Vec<TitloviResult>> {
    let (token, user_id) = get_valid_token()?;
    match search_with_token(params, &token, user_id) {
        // The stored token can be invalidated on the server before its expiry
        // date (new login elsewhere, password change on the site). Log in again
        // once instead of failing until the stored expiry passes.
        Err(e) if e.downcast_ref::<TokenRejected>().is_some() => {
            app_log!("[Titlovi] {} — logging in again", e);
            if let Ok(mut s) = crate::settings::SETTINGS.lock() {
                s.titlovi_token.clear();
                s.titlovi_token_expires = 0;
            }
            let (token, user_id) = get_valid_token()?;
            search_with_token(params, &token, user_id)
        }
        r => r,
    }
}

fn search_with_token(params: &SearchParams, token: &str, user_id: i64) -> Result<Vec<TitloviResult>> {
    app_log!("[Titlovi] GET /search query={}", params.query);

    let base_url = {
        let mut url = format!(
            "{}/search?query={}&token={}&userid={}&json=True",
            API_BASE,
            urlencod(&params.query),
            urlencod(token),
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

    let label = format!("S={:?} E={:?}", params.season, params.episode);
    let mut all_results: Vec<TitloviResult> = Vec::new();
    let mut seen_ids: std::collections::HashSet<i64> = std::collections::HashSet::new();
    let mut page = 1i64;

    loop {
        if crate::http::stopped() {
            return Err(anyhow!("cancelled"));
        }
        let url = format!("{}&pg={}", base_url, page);
        let resp = get_with_retry(&url).map_err(|e| match e {
            ureq::Error::Status(code @ (401 | 403), _) => anyhow::Error::new(TokenRejected(code)),
            e => anyhow!("Titlovi search failed: {}", http_error(e)),
        })?;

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
                date: item.date.unwrap_or_default(),
            });
        }

        app_log!("[Titlovi] [{}] pg={}/{}: {} items (total found={})",
                 label, page, total_pages, count, results_found);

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

/// Download a subtitle. Titlovi usually serves a ZIP, but sometimes a bare
/// subtitle file (.srt etc.) — the format is detected from content, not
/// from headers. Returns list of (filename, content_bytes).
pub fn download_zip(result: &TitloviResult) -> Result<Vec<(String, Vec<u8>)>> {
    let url = format!(
        "{}?type={}&mediaid={}",
        DOWNLOAD_BASE, result.media_type, result.id
    );

    app_log!("[Titlovi] GET /download mediaid={}", result.id);

    let resp = crate::http::agent().get(&url)
        .set("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| anyhow!("Titlovi download failed: {}", http_error(e)))?;

    let header_name = resp
        .header("Content-Disposition")
        .and_then(filename_from_content_disposition);

    let mut bytes: Vec<u8> = Vec::new();
    resp.into_reader()
        .read_to_end(&mut bytes)
        .map_err(|e| anyhow!("Failed to read download content: {}", e))?;

    let kind = detect_payload(&bytes);
    app_log!("[Titlovi] Downloaded {} bytes, kind={:?}, header filename={:?}",
             bytes.len(), kind, header_name);

    match kind {
        Payload::Zip => extract_zip(&bytes),
        Payload::Rar | Payload::SevenZip => extract_with_7zip(&bytes, if kind == Payload::Rar { "rar" } else { "7z" }),
        Payload::Html => Err(anyhow!("Server returned a web page instead of a subtitle")),
        Payload::Subtitle(ext) => {
            let filename = plain_subtitle_filename(header_name.as_deref(), result, ext);
            Ok(vec![(filename, bytes)])
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Payload {
    Zip,
    Rar,
    SevenZip,
    Html,
    /// Bare subtitle file; value is the extension guessed from content.
    Subtitle(&'static str),
}

fn detect_payload(bytes: &[u8]) -> Payload {
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") {
        return Payload::Zip;
    }
    if bytes.starts_with(b"Rar!\x1a\x07") {
        return Payload::Rar;
    }
    if bytes.starts_with(b"7z\xbc\xaf\x27\x1c") {
        return Payload::SevenZip;
    }

    // Text: skip BOM (UTF-8 / UTF-16) and leading whitespace, look at the start.
    let head = &bytes[..bytes.len().min(512)];
    let text: String = if head.starts_with(&[0xFF, 0xFE]) || head.starts_with(&[0xFE, 0xFF]) {
        let le = head[0] == 0xFF;
        let units: Vec<u16> = head[2..]
            .chunks_exact(2)
            .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        let h = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
        String::from_utf8_lossy(h).into_owned()
    };
    let t = text.trim_start().to_ascii_lowercase();

    if t.starts_with("<!doctype html") || t.starts_with("<html") {
        Payload::Html
    } else if t.starts_with("[script info]") {
        Payload::Subtitle("ass")
    } else if t.starts_with("webvtt") {
        Payload::Subtitle("vtt")
    } else if t.starts_with('{') {
        Payload::Subtitle("sub") // MicroDVD: {123}{456}text
    } else {
        Payload::Subtitle("srt")
    }
}

/// Extract filename from a Content-Disposition header (`filename*=` preferred).
fn filename_from_content_disposition(value: &str) -> Option<String> {
    let mut plain: Option<String> = None;
    let mut extended: Option<String> = None;
    for part in value.split(';').map(str::trim) {
        let lower = part.to_ascii_lowercase();
        if lower.starts_with("filename*=") {
            // RFC 5987: charset'lang'percent-encoded
            let v = &part["filename*=".len()..];
            let enc = v.splitn(3, '\'').nth(2).unwrap_or(v);
            extended = Some(percent_decode(enc.trim_matches('"')));
        } else if lower.starts_with("filename=") {
            plain = Some(part["filename=".len()..].trim_matches('"').to_string());
        }
    }
    extended.or(plain).filter(|s| !s.trim().is_empty())
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Safe filename for a bare (non-ZIP) subtitle: header name if it has a
/// subtitle extension, otherwise built from release/title + detected ext.
fn plain_subtitle_filename(header_name: Option<&str>, result: &TitloviResult, ext: &str) -> String {
    let sub_exts = ["srt", "ass", "ssa", "vtt", "sub"];
    if let Some(name) = header_name {
        // Strip any path components (both separators) — never trust the server.
        let base = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
        let has_sub_ext = std::path::Path::new(base)
            .extension()
            .map(|e| sub_exts.contains(&e.to_string_lossy().to_lowercase().as_str()))
            .unwrap_or(false);
        if has_sub_ext && base != "." && base != ".." && !base.starts_with('.') {
            return base.to_string();
        }
    }
    let stem = if !result.release.trim().is_empty() { &result.release } else { &result.title };
    let stem: String = stem
        .chars()
        .map(|c| if c == '/' || c == '\\' || c.is_control() { '_' } else { c })
        .collect();
    let stem = stem.trim().trim_start_matches('.');
    let stem = if stem.is_empty() { "subtitle" } else { stem };
    format!("{}.{}", stem, ext)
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

/// Extract subtitles from a RAR / 7z archive via the external 7-Zip binary
/// (`7zz` is bundled in the Flatpak; on a normal system `7z`/`7zz` from PATH).
/// The archive is written to a fresh private temp dir, extracted there, and
/// only regular subtitle files found inside are read back; the dir is always removed.
fn extract_with_7zip(bytes: &[u8], ext: &str) -> Result<Vec<(String, Vec<u8>)>> {
    use std::process::Stdio;
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let root = std::env::temp_dir().join(format!(
        "gsubtitler-arc-{}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed),
        nanos
    ));
    // create_dir (not _all): fail if it already exists.
    std::fs::create_dir(&root).map_err(|e| anyhow!("Cannot create temp dir: {}", e))?;
    let _cleanup = Cleanup(root.clone());

    let archive = root.join(format!("archive.{}", ext));
    let out_dir = root.join("out");
    std::fs::write(&archive, bytes).map_err(|e| anyhow!("Cannot write archive: {}", e))?;
    std::fs::create_dir(&out_dir).map_err(|e| anyhow!("Cannot create temp dir: {}", e))?;

    let mut child = None;
    for bin in ["7zz", "7z"] {
        match crate::tools::command(bin)
            .arg("x").arg("-y").arg("-bd")
            .arg(format!("-o{}", out_dir.display()))
            .arg("--").arg(&archive)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => { child = Some((bin, c)); break; }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(anyhow!("Failed to run {}: {}", bin, e)),
        }
    }
    let (bin, mut child) = child.ok_or_else(|| {
        anyhow!("7-Zip is not installed (needed for RAR/7z subtitles; install p7zip / 7zip)")
    })?;

    // Wait with a timeout so a broken/encrypted archive can never hang the app.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let status = loop {
        match child.try_wait().map_err(|e| anyhow!("{} wait failed: {}", bin, e))? {
            Some(st) => break st,
            None if std::time::Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(anyhow!("Archive extraction timed out"));
            }
            None => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    };
    app_log!("[Titlovi] {} exit status: {}", bin, status);

    const MAX_FILE: u64 = 20 * 1024 * 1024;
    let sub_exts = ["srt", "ass", "ssa", "vtt", "sub"];
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut stack = vec![out_dir];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            // symlink_metadata: never follow symlinks out of the extraction dir
            let Ok(md) = std::fs::symlink_metadata(e.path()) else { continue };
            if md.is_dir() {
                stack.push(e.path());
            } else if md.is_file() && md.len() <= MAX_FILE {
                let name = e.file_name().to_string_lossy().to_string();
                let ext_ok = std::path::Path::new(&name)
                    .extension()
                    .map(|x| sub_exts.contains(&x.to_string_lossy().to_lowercase().as_str()))
                    .unwrap_or(false);
                if ext_ok {
                    if let Ok(content) = std::fs::read(e.path()) {
                        files.push((name, content));
                    }
                }
            }
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));

    if files.is_empty() {
        return Err(if status.success() {
            anyhow!("No subtitle files found in archive")
        } else {
            anyhow!("Failed to extract archive (corrupt or password-protected?)")
        });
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

/// A multi-season ZIP grouped for the picker tree.
#[derive(Debug, Default, PartialEq)]
pub struct SeasonGroups {
    /// Season number → entry indices.
    pub seasons: std::collections::BTreeMap<u32, Vec<usize>>,
    /// Entries with no season in their name. The picker must show them too: they
    /// used to be left out of the tree while staying selected, so Extract wrote a
    /// file nobody saw (A Touch of Frost "S08.Benefit Of The Doubt - 1. i 2.
    /// deo.srt" extracted along with season 1).
    pub other: Vec<usize>,
}

/// Group entries by season. Returns Some only when ≥2 distinct seasons are found.
/// The season comes from the S##E## episode key, or else from the name alone
/// ("S08.Title", "Season 8", "Sezona 8") for files without an episode number.
/// Used to render multi-season ZIPs (e.g. "Sve sezone" packs) as a tree.
pub fn group_by_season(entries: &[ZipEntry]) -> Option<SeasonGroups> {
    let mut g = SeasonGroups::default();
    let key = regex::Regex::new(r"(?i)^S(\d{1,2})E\d{1,3}$").unwrap();
    let name = regex::Regex::new(r"(?i)(?:^|[^a-z0-9])(?:S|Season[ ._-]?|Sezona[ ._-]?)(\d{1,2})(?:[^0-9]|$)").unwrap();
    for (i, e) in entries.iter().enumerate() {
        let base = basename(&e.filename);
        let season = key
            .captures(&e.episode_key)
            .or_else(|| name.captures(&base))
            .and_then(|c| c[1].parse::<u32>().ok());
        match season {
            Some(s) => g.seasons.entry(s).or_default().push(i),
            None => g.other.push(i),
        }
    }
    if g.seasons.len() < 2 {
        return None;
    }
    Some(g)
}

pub fn analyze_zip_entries(files: Vec<(String, Vec<u8>)>) -> (ZipContents, Vec<ZipEntry>) {
    let mut entries: Vec<ZipEntry> = files
        .into_iter()
        .map(|(filename, bytes)| {
            let variant = detect_variant(&filename);
            ZipEntry {
                filename,
                bytes,
                episode_key: String::new(),
                variant,
                selected: false,
            }
        })
        .collect();

    if entries.len() == 1 {
        entries[0].selected = true;
        return (ZipContents::Single, entries);
    }

    // Try episode-marker patterns in priority order. Use the first pattern that
    // matches ≥2 entries — single isolated matches are likely false positives
    // (e.g. resolution "1080" or codec "x265") and don't justify season-pack mode.
    let names: Vec<String> = entries.iter().map(|e| e.filename.clone()).collect();
    let patterns: [fn(&str) -> Option<String>; 5] = [
        match_se_full,        // "S07E01"
        match_nxn,            // "07x01"
        match_leading_num,    // "01. Title", "01 - Title", "01_title"
        match_numeric_se,     // "101 - Title" → S01E01, "212" → S02E12
        match_part,           // "Part 1", "Epizoda 8", "Episode_08", "Deo 2"
    ];
    for pat in patterns {
        let keys: Vec<String> = names.iter().map(|n| pat(n).unwrap_or_default()).collect();
        let unique_non_empty: std::collections::HashSet<&str> = keys
            .iter()
            .map(|k| k.as_str())
            .filter(|k| !k.is_empty())
            .collect();
        if unique_non_empty.len() >= 2 {
            for (e, k) in entries.iter_mut().zip(keys.into_iter()) {
                e.episode_key = k;
            }
            break;
        }
    }

    let non_empty_keys: std::collections::HashSet<&str> = entries
        .iter()
        .map(|e| e.episode_key.as_str())
        .filter(|k| !k.is_empty())
        .collect();
    let unique_variants: std::collections::HashSet<&str> =
        entries.iter().map(|e| e.variant.as_str()).collect();

    // Season pack only when ≥2 distinct episode markers detected — single shared
    // marker (e.g. all entries are "E01" with different encodings) stays MultiEncoding.
    let is_season_pack = non_empty_keys.len() > 1;
    let has_multi_encoding = unique_variants.len() > 1;

    let kind = match (is_season_pack, has_multi_encoding) {
        (false, _) => ZipContents::MultiEncoding,
        (true, false) => ZipContents::SeasonPack,
        (true, true) => ZipContents::SeasonPackMultiEncoding,
    };

    if is_season_pack {
        // Episode order, not ZIP/text order ("Epizoda 1, 10, 11, …, 2"). Stable,
        // so the variants of one episode keep their order.
        entries.sort_by_key(|e| episode_key_order(&e.episode_key));
    }

    // Auto-select: prefer latin variant. MultiEncoding renames the FIRST selected
    // file to the video name, so with no variant info select only the first file:
    // selecting all of several unrecognized files used to load e.g. "Epizoda 1.srt"
    // as the subtitle of episode 8.
    let preferred = preferred_variant(&entries);
    for (i, entry) in entries.iter_mut().enumerate() {
        entry.selected = match kind {
            ZipContents::Single => true,
            ZipContents::MultiEncoding if preferred.is_empty() => i == 0,
            ZipContents::MultiEncoding => entry.variant == preferred,
            ZipContents::SeasonPack => true,
            ZipContents::SeasonPackMultiEncoding => entry.variant == preferred,
        };
    }

    (kind, entries)
}

fn basename(filename: &str) -> String {
    std::path::Path::new(filename)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| filename.to_string())
}

/// Standard "S07E01" pattern.
fn match_se_full(filename: &str) -> Option<String> {
    let name = basename(filename);
    // No \b before "S": packs name files like "ElementaryS01E02.srt". The episode
    // must not be followed by a digit ("E010" = 10), same rule as the rename panel.
    let re = regex::Regex::new(r"(?i)S(\d{1,2})[ ._-]?E(\d{1,3})(?:\D|$)").unwrap();
    let c = re.captures(&name)?;
    Some(format!(
        "S{:02}E{:02}",
        c[1].parse::<u32>().unwrap_or(0),
        c[2].parse::<u32>().unwrap_or(0)
    ))
}

/// "07x01" pattern (alternate season-pack convention).
fn match_nxn(filename: &str) -> Option<String> {
    let name = basename(filename);
    let re = regex::Regex::new(r"(?i)\b(\d{1,2})x(\d{1,3})\b").unwrap();
    let c = re.captures(&name)?;
    Some(format!(
        "S{:02}E{:02}",
        c[1].parse::<u32>().unwrap_or(0),
        c[2].parse::<u32>().unwrap_or(0)
    ))
}

/// Leading number prefix: "01.", "01 -", "01_", "01 ".
fn match_leading_num(filename: &str) -> Option<String> {
    let name = basename(filename);
    let re = regex::Regex::new(r"^\s*0*(\d{1,2})[\s\.\-_]").unwrap();
    let c = re.captures(&name)?;
    let n = c[1].parse::<u32>().ok()?;
    if (1..=99).contains(&n) {
        Some(format!("E{:02}", n))
    } else {
        None
    }
}

/// Numeric S+E code at start: "101 - Title" → S01E01, "212 - X" → S02E12.
/// First digit = season, last two = episode. Must be at start, followed by non-digit.
fn match_numeric_se(filename: &str) -> Option<String> {
    let name = basename(filename);
    let re = regex::Regex::new(r"^(\d)(\d{2})(?:\D|$)").unwrap();
    let c = re.captures(&name)?;
    let s = c[1].parse::<u32>().unwrap_or(0);
    let e = c[2].parse::<u32>().unwrap_or(0);
    if s >= 1 && e >= 1 {
        Some(format!("S{:02}E{:02}", s, e))
    } else {
        None
    }
}

/// "Part 1", "Epizoda 8", "Episode_08", "Ep.3", "Deo 2", "Dio-4" → episode N.
fn match_part(filename: &str) -> Option<String> {
    let stem = std::path::Path::new(&basename(filename))
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    episode_word_number(&stem).map(|n| format!("E{:02}", n))
}

/// Episode number written as a word + number, with no season: "Epizoda 8",
/// "Episode_08", "Ep.3", "Deo 2", "Dio-4", "Part 1". The word must not be the
/// end of a longer word ("Video 2", "Sleep 5", "Model 3" are not episodes).
/// Shared with the rename panel.
pub fn episode_word_number(stem: &str) -> Option<u32> {
    static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)(?:^|[^\p{L}])(?:epizoda|episoda|episode|ep|deo|dio|part)[\s._-]*0*(\d{1,3})(?:\D|$)",
        )
        .unwrap()
    });
    let n = RE.captures(stem)?[1].parse::<u32>().ok()?;
    (1..=999).contains(&n).then_some(n)
}

/// Sort key for an episode key ("S01E08" → (1, 8), "E08" → (0, 8)); files
/// without a key go last. Keeps "Epizoda 2" before "Epizoda 10".
fn episode_key_order(key: &str) -> (u32, u32, u32) {
    static RE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"^(?:S(\d+))?E(\d+)$").unwrap());
    match RE.captures(key) {
        Some(c) => (
            0,
            c.get(1).and_then(|m| m.as_str().parse().ok()).unwrap_or(0),
            c[2].parse().unwrap_or(0),
        ),
        None => (1, 0, 0),
    }
}

/// Encoding/script variant from whole filename tokens ("Film.cir.srt", "Film_LAT_1250.srt",
/// "Film [UTF-8].srt"). Substrings are not enough: "Circle" is not Cyrillic and
/// "Platoon" / "Atlantis" / "Translated" are not Latin.
fn detect_variant(filename: &str) -> String {
    static TOKEN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"^(?:(cyr|cyrillic|cir|ciril|cirilica|ћир|ћирилица)|(lat|latin|latinica)|(utf|utf8|unicode))?(?:cp|win|windows)?(1250|1251)?$",
        )
        .unwrap()
    });
    let stem = std::path::Path::new(filename)
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let (mut cyr, mut lat, mut utf) = (false, false, false);
    for tok in stem.split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty()) {
        let Some(c) = TOKEN.captures(tok) else { continue };
        // "lat1251" = Latin script in a 1251 file — the codepage decides, as before.
        match c.get(4).map(|m| m.as_str()) {
            Some("1251") => cyr = true,
            Some("1250") if c.get(1).is_none() => lat = true,
            _ => {}
        }
        cyr |= c.get(1).is_some();
        lat |= c.get(2).is_some();
        utf |= c.get(3).is_some();
    }
    if cyr {
        "cyrillic".to_string()
    } else if lat {
        "latin".to_string()
    } else if utf {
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
    // Release tags only count as whole tokens: "dv" must not cut "The.Adventures",
    // "aac" must not cut "Isaac", "proper" must not cut "Property".
    static CUT: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)(?:^|[^a-z0-9])((?:19|20)\d{2}[^a-z0-9]+(?:19|20)\d{2}|(?:480|576|720|1080|2160)[ip]|4k|uhd|bluray|blu-ray|bdrip|brrip|webrip|web-?dl|hdtv|pdtv|dvdrip|x264|x265|hevc|avc|h\.?264|h\.?265|hdr10\+?|hdr|dv|dolby|atmos|aac|ac3|dts|remux|proper|repack|extended|theatrical|directors\.?cut|tigole|yify|rarbg|ettv|fgt|\d+bit)(?:[^a-z0-9]|$)",
        )
        .unwrap()
    });
    // "WEB" / streaming-service and edition tags are title words too ("Charlotte's
    // Web", "Uncut Gems", "IMAX: Hubble 3D"), so they only count right after the
    // year: "Tenet.2020.WEB.h264" (Titlovi finds nothing for "Tenet 2020 WEB"),
    // "Limitless.2011.Unrated.Extended-Cut" (nothing for "Limitless 2011 Unrated").
    static AFTER_YEAR: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)(?:^|[^a-z0-9])(?:19|20)\d{2}[^a-z0-9]+(web|amzn|nf|dsnp|dsny|hmax|atvp|hulu|pcok|itunes|unrated|uncut|uncensored|remastered|restored|imax|criterion|limited|internal|final[^a-z0-9]?cut|special[^a-z0-9]?edition|collectors|anniversary|open[^a-z0-9]?matte|dc)(?:[^a-z0-9]|$)",
        )
        .unwrap()
    });
    static YEAR: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?:^|[^0-9])((?:19|20)\d{2})(?:[^0-9]|$)").unwrap());

    let (cut_pos, mut year) = match CUT.captures(raw) {
        Some(c) => {
            let m = c.get(1).unwrap();
            let tag = m.as_str();
            if tag.chars().filter(|c| c.is_ascii_digit()).count() == 8 {
                // "Blade.Runner.2049.2017" → title keeps 2049, year = 2017 (last 4 digits)
                let second = tag.len() - 4;
                (m.start() + second, Some(tag[second..].to_string()))
            } else {
                (m.start(), None)
            }
        }
        None => (raw.len(), None),
    };
    let cut_pos = match AFTER_YEAR.captures(raw) {
        Some(c) => cut_pos.min(c.get(1).unwrap().start()),
        None => cut_pos,
    };
    if year.is_none() {
        year = YEAR.captures(raw).map(|c| c[1].to_string());
    }
    let title_part = &raw[..cut_pos];

    let cleaned = title_part
        .trim_end_matches(|c: char| !c.is_alphanumeric())
        .replace(['(', ')', '[', ']', '.', '_'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    if let Some(yr) = year {
        if !cleaned.split(' ').any(|w| w == yr) {
            return format!("{} {}", cleaned, yr);
        }
    }
    cleaned
}

/// Detect S##E## or NxN in a query/filename and return (show_name, season, episode).
/// Show name = everything BEFORE the marker (the episode title after it is dropped).
/// "Game of Thrones S01E01 Winter Is Coming" → ("Game of Thrones", Some(1), Some(1))
/// "Boardwalk Empire 01x01 BluRay" → ("Boardwalk Empire", Some(1), Some(1))
/// "Frozen II 2019" → ("Frozen II 2019", None, None)
pub fn parse_series(query: &str) -> (String, Option<u32>, Option<u32>) {
    // Try S##E## first (most explicit). No \b around it: "ElementaryS01E02" (glued
    // to the title) and "S01E23E24" (double episode → E23) must still be series.
    // "S01 E02" / "S01.E02" are accepted too; a digit after the episode is not.
    let re_se = regex::Regex::new(r"(?i)S(\d{1,2})[ ._-]?E(\d{1,3})(?:\D|$)").unwrap();
    if let Some(caps) = re_se.captures(query) {
        let season = caps[1].parse::<u32>().ok();
        let episode = caps[2].parse::<u32>().ok();
        let m = caps.get(0).unwrap();
        let show = query[..m.start()].trim()
            .split_whitespace().collect::<Vec<_>>().join(" ");
        return (show, season, episode);
    }
    // Fallback: NxN (e.g. "01x01"). Constrained to season 1-99, episode 1-999
    // so resolutions like "1080x720" can't accidentally match (rejected by episode>999 check).
    let re_nxn = regex::Regex::new(r"\b(\d{1,2})x(\d{1,3})\b").unwrap();
    if let Some(caps) = re_nxn.captures(query) {
        let s = caps[1].parse::<u32>().ok();
        let e = caps[2].parse::<u32>().ok();
        if let (Some(sn), Some(ep)) = (s, e) {
            if (1..=99).contains(&sn) && (1..=999).contains(&ep) {
                let m = caps.get(0).unwrap();
                let show = query[..m.start()].trim()
                    .split_whitespace().collect::<Vec<_>>().join(" ");
                return (show, Some(sn), Some(ep));
            }
        }
    }
    (query.to_string(), None, None)
}

// ── Sorting ────────────────────────────────────────────────────

/// Scope rank when an episode is being searched:
///   0 = series-wide pack ("Sve sezone": season==0)
///   1 = season-N pack (season==N, episode==0)
///   2 = individual episode in season N
///   3 = anything else (other-season noise — should be filtered before sorting)
fn scope_rank(r: &TitloviResult, req_season: i64) -> u32 {
    if r.is_series_pack() { 0 }
    else if r.season == req_season && r.is_season_pack() { 1 }
    else if r.season == req_season { 2 }
    else { 3 }
}

/// Sort results by user's configured priorities.
/// `search_ctx` is `Some((season, episode))` for series searches; the binary "pack vs episode"
/// rank is replaced by a 3-tier scope rank (series pack → season pack → episode).
pub fn sort_results(results: &mut Vec<TitloviResult>, search_ctx: Option<(u32, u32)>) {
    let s = crate::settings::SETTINGS.lock().unwrap();
    let sort1_enabled = s.titlovi_sort1_enabled;
    let sort1_pack_first = s.titlovi_sort1_mode == "season_pack";
    let sort2_enabled = s.titlovi_sort2_enabled;
    // Order from Preferences › Languages
    let lang_order: Vec<String> = crate::catalog::titlovi_names_for(&s.languages)
        .iter()
        .map(|x| normalize_lang(x))
        .collect();
    let sort3_enabled = s.titlovi_sort3_enabled;
    let sort3_mode = s.titlovi_sort3_mode.clone();
    drop(s);

    // Language priority map: settings order, then unknown.
    let mut lang_rank = std::collections::HashMap::<String, usize>::new();
    let mut next = 0;
    for l in &lang_order {
        if !lang_rank.contains_key(l) {
            lang_rank.insert(l.clone(), next);
            next += 1;
        }
    }

    let req_season = search_ctx.map(|(s, _)| s as i64);

    // Stable sort preserves API order as final tiebreaker.
    results.sort_by(|a, b| {
        // Sort 1: scope rank for series searches; binary pack/episode otherwise.
        if sort1_enabled {
            if let Some(req_s) = req_season {
                let a_rank = scope_rank(a, req_s);
                let b_rank = scope_rank(b, req_s);
                if a_rank != b_rank {
                    // Always series-pack → season-pack → episode regardless of pack_first
                    // (when episode is searched the natural order is broadest → narrowest).
                    return a_rank.cmp(&b_rank);
                }
            } else {
                let a_pack = a.is_season_pack();
                let b_pack = b.is_season_pack();
                if a_pack != b_pack {
                    return if sort1_pack_first {
                        b_pack.cmp(&a_pack)
                    } else {
                        a_pack.cmp(&b_pack)
                    };
                }
            }
        }

        // Sort 2: language grouping.
        if sort2_enabled {
            let unknown = lang_rank.len();
            let a_rank = *lang_rank.get(&normalize_lang(&a.language)).unwrap_or(&unknown);
            let b_rank = *lang_rank.get(&normalize_lang(&b.language)).unwrap_or(&unknown);
            if a_rank != b_rank {
                return a_rank.cmp(&b_rank);
            }
        }

        // Sort 3: within group, by chosen criterion.
        if sort3_enabled {
            match sort3_mode.as_str() {
                "rating" => return b.rating.partial_cmp(&a.rating).unwrap_or(std::cmp::Ordering::Equal),
                "downloads" => return b.download_count.cmp(&a.download_count),
                "date" | _ => return b.date.cmp(&a.date), // newest first (lex sort works for ISO/numeric)
            }
        }

        std::cmp::Ordering::Equal
    });
}

// ── Helpers ────────────────────────────────────────────────────

/// The API allows ~10 requests in a burst, then answers 429 with `Retry-After: 10`
/// (measured 2026-12). One episode search is 3 queries and a long series has
/// many pages, so wait and retry instead of failing.
const MAX_RATE_LIMIT_RETRIES: u32 = 3;

fn get_with_retry(url: &str) -> std::result::Result<ureq::Response, ureq::Error> {
    let mut attempt = 0;
    loop {
        let request = crate::http::agent().get(url).timeout(crate::http::SEARCH_TIMEOUT);
        match request.set("User-Agent", USER_AGENT).call() {
            Err(ureq::Error::Status(429, resp)) if attempt < MAX_RATE_LIMIT_RETRIES => {
                attempt += 1;
                let wait = resp
                    .header("Retry-After")
                    .and_then(|v| v.trim().parse::<u64>().ok())
                    .unwrap_or(10)
                    .clamp(1, 30);
                app_log!("[Titlovi] Rate limited (HTTP 429), waiting {} s (retry {}/{})",
                         wait, attempt, MAX_RATE_LIMIT_RETRIES);
                crate::http::pause(std::time::Duration::from_secs(wait));
                if crate::http::stopped() {
                    return Err(ureq::Error::Status(429, resp));
                }
            }
            r => return r,
        }
    }
}

/// Error text without the request URL: search URLs carry the token and the
/// login URL carries the password, and this text ends up in the log and the UI.
fn http_error(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, _) => {
            let hint = match code {
                401 | 403 if cfg!(windows) => " (check username and password in Settings)",
                401 | 403 => " (check username and password in Preferences)",
                429 => " (too many requests, try again in a few seconds)",
                _ => "",
            };
            format!("HTTP {code}{hint}")
        }
        ureq::Error::Transport(t) => crate::http::transport_error(&t),
    }
}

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

/// Returns Pango markup with the language word colored.
/// Picks lighter/darker variants per current theme for readability.
pub fn lang_markup(language: &str, dark: bool) -> String {
    let escaped = language
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    match lang_color(language, dark) {
        Some(c) => format!("<span foreground=\"{}\" weight=\"bold\" size=\"larger\">{}</span>", c, escaped),
        None => escaped,
    }
}

/// Color of a Titlovi language word (lighter in the dark theme), None = default text color
pub fn lang_color(language: &str, dark: bool) -> Option<&'static str> {
    match normalize_lang(language).as_str() {
        // (dark_theme — lighter, light_theme — darker)
        "srpski" => Some(if dark { "#33d17a" } else { "#1a6e47" }),
        "cirilica" => Some(if dark { "#f6d32d" } else { "#8a5e00" }),
        "hrvatski" => Some(if dark { "#62a0ea" } else { "#1a5fb4" }),
        "bosanski" => Some(if dark { "#ff9d3b" } else { "#a83800" }),
        "engleski" => Some(if dark { "#c061cb" } else { "#5e2d75" }),
        _ => None,
    }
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

#[cfg(test)]
mod clean_query_tests {
    use super::clean_query;

    #[test]
    fn tags_cut_only_as_whole_tokens() {
        assert_eq!(clean_query("Elementary.S01E02.1080p.WEBRip.x265-RARBG"), "Elementary S01E02");
        assert_eq!(clean_query("The.Adventures.of.Tintin.2011.1080p.BluRay"), "The Adventures of Tintin 2011");
        assert_eq!(clean_query("Isaac.2020.WEBRip.x264"), "Isaac 2020");
        assert_eq!(clean_query("Property.Brothers.S01E01.HDTV"), "Property Brothers S01E01");
        assert_eq!(clean_query("Edvard.Munch.1974.DVDRip"), "Edvard Munch 1974");
        assert_eq!(clean_query("Blade.Runner.2049.2017.1080p.BluRay"), "Blade Runner 2049 2017");
        assert_eq!(clean_query("1917.2019.1080p.BluRay"), "1917 2019");
        assert_eq!(clean_query("Elementary.(2012).S01E05"), "Elementary (2012) S01E05".replace(['(', ')'], "").split_whitespace().collect::<Vec<_>>().join(" "));
        assert_eq!(clean_query("Frozen II (2019) [1080p]"), "Frozen II 2019");
        assert_eq!(clean_query("Tenet.2020.WEB.h264-GRP"), "Tenet 2020");
        assert_eq!(clean_query("Tenet.2020.AMZN.WEB-DL.DDP5.1"), "Tenet 2020");
        assert_eq!(clean_query("Charlottes.Web.2006.1080p.BluRay"), "Charlottes Web 2006");
        assert_eq!(clean_query("Show.S01E01.NF.WEB.h264"), "Show S01E01 NF WEB");
        assert_eq!(clean_query("Limitless.2011.Unrated.Extended-Cut.4K.UHD.BluRay.DTS.H265-MassModz"), "Limitless 2011");
        assert_eq!(clean_query("Limitless (2011) UNRATED 720p"), "Limitless 2011");
        assert_eq!(clean_query("Aliens.1986.Special.Edition.Remastered.1080p"), "Aliens 1986");
        assert_eq!(clean_query("Blade.Runner.1982.Final.Cut.2160p"), "Blade Runner 1982");
        assert_eq!(clean_query("Uncut.Gems.2019.1080p.WEBRip"), "Uncut Gems 2019");
        assert_eq!(clean_query("Limitless.2011.DC.1080p"), "Limitless 2011");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn season_groups_keep_files_without_episode() {
        let e = |name: &str, key: &str| ZipEntry {
            filename: name.into(),
            bytes: Vec::new(),
            episode_key: key.into(),
            variant: String::new(),
            selected: true,
        };
        let entries = vec![
            e("S01.E1.Care and protection.srt", "S01E01"),
            e("S01.E2.Not with kindness.srt", "S01E02"),
            e("S02.E1.Nothing to hide.srt", "S02E01"),
            e("S08.Benefit Of The Doubt - 1. i 2. deo.srt", ""),
            e("Season 9 - Held in trust.srt", ""),
            e("Readme.srt", ""),
            e("Specials.srt", ""),
        ];
        let g = group_by_season(&entries).unwrap();
        assert_eq!(g.seasons.get(&1), Some(&vec![0, 1]));
        assert_eq!(g.seasons.get(&2), Some(&vec![2]));
        assert_eq!(g.seasons.get(&8), Some(&vec![3]));
        assert_eq!(g.seasons.get(&9), Some(&vec![4]));
        assert_eq!(g.other, vec![5, 6]);
        // One season only: no tree.
        assert!(group_by_season(&entries[..2]).is_none());
    }

    use super::*;

    fn res(release: &str, title: &str) -> TitloviResult {
        TitloviResult {
            id: 1, media_type: 1, title: title.into(), language: "Srpski".into(),
            release: release.into(), season: 0, episode: 0, download_count: 0,
            rating: 0.0, year: 0, date: String::new(),
        }
    }

    #[test]
    fn classifies_packs_like_the_api() {
        let mk = |media_type, season, episode| TitloviResult {
            media_type, season, episode, ..res("", "")
        };
        // Values seen live: movie S-1 E-1, Friends all-season packs S0 E0 and S0 E-1.
        assert!(!mk(1, -1, -1).is_series_pack() && !mk(1, -1, -1).is_season_pack());
        assert!(mk(2, 0, 0).is_series_pack());
        assert!(mk(2, 0, -1).is_series_pack());
        assert!(!mk(2, 0, 5).is_series_pack()); // special, not a pack
        assert!(mk(2, 1, 0).is_season_pack() && mk(2, 1, -1).is_season_pack());
        assert!(!mk(2, 1, 2).is_season_pack());
        assert_eq!(scope_rank(&mk(2, 0, -1), 1), 0);
        assert_eq!(scope_rank(&mk(2, 1, -1), 1), 1);
        assert_eq!(scope_rank(&mk(2, 1, 2), 1), 2);
    }

    #[test]
    fn recognizes_word_number_episodes() {
        assert_eq!(episode_word_number("Epizoda 8"), Some(8));
        assert_eq!(episode_word_number("Episode_08"), Some(8));
        assert_eq!(episode_word_number("Elementary - Ep.3"), Some(3));
        assert_eq!(episode_word_number("Deo 2"), Some(2));
        assert_eq!(episode_word_number("Dio-04"), Some(4));
        assert_eq!(episode_word_number("Part 1"), Some(1));
        assert_eq!(episode_word_number("Video 2"), None);
        assert_eq!(episode_word_number("Sleep 5"), None);
        assert_eq!(episode_word_number("Model 3"), None);
        assert_eq!(episode_word_number("Epizoda"), None);
    }

    #[test]
    fn zip_with_epizoda_names_is_a_season_pack() {
        // ZIP as served for "Elementary S01" season pack (screenshot 2026-12).
        let mut files: Vec<(String, Vec<u8>)> = (1..=24)
            .map(|n| (format!("Epizoda {n}.srt"), Vec::new()))
            .collect();
        files.sort(); // ZIP order: 1, 10, 11, …, 19, 2, 20, …
        let (kind, entries) = analyze_zip_entries(files);
        assert_eq!(kind, ZipContents::SeasonPack);
        let names: Vec<_> = entries.iter().map(|e| e.filename.as_str()).collect();
        assert_eq!(&names[..3], &["Epizoda 1.srt", "Epizoda 2.srt", "Epizoda 3.srt"]);
        assert_eq!(entries[7].episode_key, "E08");
        assert!(entries.iter().all(|e| e.selected));
    }

    #[test]
    fn unrecognized_files_select_only_the_first() {
        // No episode markers and no variants: only one file may become the
        // video's subtitle.
        let files = vec![
            ("Prvi.srt".to_string(), Vec::new()),
            ("Drugi.srt".to_string(), Vec::new()),
            ("Treci.srt".to_string(), Vec::new()),
        ];
        let (kind, entries) = analyze_zip_entries(files);
        assert_eq!(kind, ZipContents::MultiEncoding);
        let sel: Vec<_> = entries.iter().map(|e| e.selected).collect();
        assert_eq!(sel, vec![true, false, false]);
        // With variants the preferred one is still chosen.
        let files = vec![
            ("Film.cir.srt".to_string(), Vec::new()),
            ("Film.lat.srt".to_string(), Vec::new()),
        ];
        let (_, entries) = analyze_zip_entries(files);
        assert!(!entries[0].selected && entries[1].selected);
    }

    #[test]
    fn parses_series_markers() {
        assert_eq!(parse_series("Elementary S01E02"), ("Elementary".into(), Some(1), Some(2)));
        // Double episode → first episode (was: searched as a movie).
        assert_eq!(parse_series("Elementary S01E23E24"), ("Elementary".into(), Some(1), Some(23)));
        assert_eq!(parse_series("Elementary S01E23-E24"), ("Elementary".into(), Some(1), Some(23)));
        // Glued to the title, as in Titlovi pack file names.
        assert_eq!(parse_series("ElementaryS01E02"), ("Elementary".into(), Some(1), Some(2)));
        assert_eq!(parse_series("Elementary S01 E02"), ("Elementary".into(), Some(1), Some(2)));
        assert_eq!(parse_series("Show S01E010"), ("Show".into(), Some(1), Some(10)));
        assert_eq!(parse_series("Elementary 1x05"), ("Elementary".into(), Some(1), Some(5)));
        assert_eq!(parse_series("Frozen II 2019"), ("Frozen II 2019".into(), None, None));
        assert_eq!(parse_series("Movie 1920x1080"), ("Movie 1920x1080".into(), None, None));
        let cleaned = clean_query("Elementary.S01E23E24.1080p.WEBRip.x265-RARBG");
        assert_eq!(parse_series(&cleaned), ("Elementary".into(), Some(1), Some(23)));
    }

    #[test]
    fn detects_variant_from_whole_tokens() {
        assert_eq!(detect_variant("Film.2017.cir.srt"), "cyrillic");
        assert_eq!(detect_variant("Film_CYR.srt"), "cyrillic");
        assert_eq!(detect_variant("Film.cp1251.srt"), "cyrillic");
        assert_eq!(detect_variant("Film-Win1250.srt"), "latin");
        assert_eq!(detect_variant("Film.1251.srt"), "cyrillic");
        assert_eq!(detect_variant("Film.lat1251.srt"), "cyrillic");
        assert_eq!(detect_variant("Film.lat.srt"), "latin");
        assert_eq!(detect_variant("Film [Latinica].srt"), "latin");
        assert_eq!(detect_variant("Film.1250.srt"), "latin");
        assert_eq!(detect_variant("Film [UTF-8].srt"), "utf8");
        assert_eq!(detect_variant("Film.unicode.srt"), "utf8");
        // Title words are not variants.
        assert_eq!(detect_variant("The.Circle.2017.srt"), "");
        assert_eq!(detect_variant("The.Circle.2017.lat.srt"), "latin");
        assert_eq!(detect_variant("Platoon.1986.srt"), "");
        assert_eq!(detect_variant("Atlantis.cyr.srt"), "cyrillic");
        assert_eq!(detect_variant("Lost.in.Translation.srt"), "");
        assert_eq!(detect_variant("Mr.Robot.S01E01.srt"), "");
    }

    #[test]
    fn detects_payload_kinds() {
        assert_eq!(detect_payload(b"PK\x03\x04rest"), Payload::Zip);
        assert_eq!(detect_payload(b"Rar!\x1a\x07\x00"), Payload::Rar);
        assert_eq!(detect_payload(b"1\r\n00:00:01,000 --> 00:00:02,000\r\nHi\r\n"), Payload::Subtitle("srt"));
        assert_eq!(detect_payload(b"\xEF\xBB\xBF1\n00:00:01,000 --> 00:00:02,000\n"), Payload::Subtitle("srt"));
        assert_eq!(detect_payload(b"\xEF\xBB\xBF[Script Info]\nTitle: x"), Payload::Subtitle("ass"));
        assert_eq!(detect_payload(b"WEBVTT\n\n"), Payload::Subtitle("vtt"));
        assert_eq!(detect_payload(b"{1}{50}Zdravo"), Payload::Subtitle("sub"));
        assert_eq!(detect_payload(b"  <!DOCTYPE html><html>"), Payload::Html);
        // UTF-16 LE BOM + "WEBVTT"
        let mut u16le = vec![0xFF, 0xFE];
        for c in "WEBVTT".encode_utf16() { u16le.extend_from_slice(&c.to_le_bytes()); }
        assert_eq!(detect_payload(&u16le), Payload::Subtitle("vtt"));
    }

    #[test]
    fn parses_content_disposition() {
        assert_eq!(
            filename_from_content_disposition(r#"attachment; filename="Film.2020.srt""#).as_deref(),
            Some("Film.2020.srt")
        );
        assert_eq!(
            filename_from_content_disposition("attachment; filename=a.srt; filename*=UTF-8''%C4%8Cudo.srt").as_deref(),
            Some("Čudo.srt")
        );
        assert_eq!(filename_from_content_disposition("attachment"), None);
    }

    #[test]
    fn plain_filename_is_safe() {
        let r = res("Film.2020.1080p", "Film");
        assert_eq!(plain_subtitle_filename(Some("x.srt"), &r, "srt"), "x.srt");
        assert_eq!(plain_subtitle_filename(Some("../../etc/evil.srt"), &r, "srt"), "evil.srt");
        assert_eq!(plain_subtitle_filename(Some("..\\x.srt"), &r, "srt"), "x.srt");
        assert_eq!(plain_subtitle_filename(Some("download.php"), &r, "srt"), "Film.2020.1080p.srt");
        assert_eq!(plain_subtitle_filename(None, &r, "ass"), "Film.2020.1080p.ass");
        assert_eq!(plain_subtitle_filename(None, &res("", "A/B"), "srt"), "A_B.srt");
        assert_eq!(plain_subtitle_filename(None, &res("", ""), "srt"), "subtitle.srt");
    }
}

#[cfg(test)]
mod archive_tests {
    use super::*;
    use std::process::Command;

    fn have(bin: &str) -> bool {
        Command::new(bin).output().is_ok()
    }

    #[test]
    fn extracts_7z_and_rar_via_7zip() {
        let bin = if have("7zz") { "7zz" } else if have("7z") { "7z" } else { return };
        let d = std::env::temp_dir().join(format!("gsub-arc-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("sub/a.srt"), "1\n00:00:01,000 --> 00:00:02,000\nHi\n").unwrap();
        std::fs::write(d.join("sub/readme.txt"), "x").unwrap();
        let out = d.join("t.7z");
        assert!(Command::new(bin).current_dir(&d).args(["a", "-bd"]).arg(&out).arg("sub").output().unwrap().status.success());
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(detect_payload(&bytes), Payload::SevenZip);
        let files = extract_with_7zip(&bytes, "7z").unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].0, "a.srt");
        assert!(extract_with_7zip(b"garbage", "7z").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
