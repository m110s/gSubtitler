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

    let label = format!("S={:?} E={:?}", params.season, params.episode);
    let mut all_results: Vec<TitloviResult> = Vec::new();
    let mut seen_ids: std::collections::HashSet<i64> = std::collections::HashSet::new();
    let mut page = 1i64;

    loop {
        let url = format!("{}&pg={}", base_url, page);
        let resp = crate::http::agent().get(&url)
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
        .map_err(|e| anyhow!("Titlovi download failed: {}", e))?;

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
    use std::process::{Command, Stdio};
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
        match Command::new(bin)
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

/// Group entries by season key. Returns Some(map) only when ≥2 distinct
/// seasons are detected from S##E## episode_keys. Map: season_num → entry indices.
/// Used to render multi-season ZIPs (e.g. "Sve sezone" packs) as a tree.
pub fn group_by_season(entries: &[ZipEntry]) -> Option<std::collections::BTreeMap<u32, Vec<usize>>> {
    let mut groups: std::collections::BTreeMap<u32, Vec<usize>> = std::collections::BTreeMap::new();
    let re = regex::Regex::new(r"(?i)^S(\d{1,2})E\d{1,3}$").unwrap();
    for (i, e) in entries.iter().enumerate() {
        if let Some(c) = re.captures(&e.episode_key) {
            let s = c[1].parse::<u32>().unwrap_or(0);
            groups.entry(s).or_default().push(i);
        }
    }
    if groups.len() < 2 {
        return None;
    }
    Some(groups)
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
        match_part,           // "Part 1", "part_2"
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

/// "Part 1", "Part_2", "part-3", "part.4" → episode N.
fn match_part(filename: &str) -> Option<String> {
    let name = basename(filename);
    let re = regex::Regex::new(r"(?i)part[-_.\s]?(\d+)").unwrap();
    let c = re.captures(&name)?;
    let n = c[1].parse::<u32>().ok()?;
    if (1..=999).contains(&n) {
        Some(format!("E{:02}", n))
    } else {
        None
    }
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

/// Detect S##E## or NxN in a query/filename and return (show_name, season, episode).
/// Show name = everything BEFORE the marker (the episode title after it is dropped).
/// "Game of Thrones S01E01 Winter Is Coming" → ("Game of Thrones", Some(1), Some(1))
/// "Boardwalk Empire 01x01 BluRay" → ("Boardwalk Empire", Some(1), Some(1))
/// "Frozen II 2019" → ("Frozen II 2019", None, None)
pub fn parse_series(query: &str) -> (String, Option<u32>, Option<u32>) {
    // Try S##E## first (most explicit).
    let re_se = regex::Regex::new(r"(?i)\bS(\d{1,2})E(\d{1,3})\b").unwrap();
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
    if r.season == 0 { 0 }
    else if r.season == req_season && r.episode == 0 { 1 }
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
    let sort2_first_lang_norm = normalize_lang(&s.titlovi_sort2_first_language);
    let lang_order: Vec<String> = s.titlovi_languages
        .split('|')
        .map(|x| normalize_lang(x.trim()))
        .filter(|x| !x.is_empty())
        .collect();
    let sort3_enabled = s.titlovi_sort3_enabled;
    let sort3_mode = s.titlovi_sort3_mode.clone();
    drop(s);

    // Build language priority map: chosen-first lang gets rank 0, then settings order, then unknown.
    let mut lang_rank = std::collections::HashMap::<String, usize>::new();
    if !sort2_first_lang_norm.is_empty() {
        lang_rank.insert(sort2_first_lang_norm.clone(), 0);
    }
    let mut next = lang_rank.len();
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
                let a_pack = a.season > 0 && a.episode == 0;
                let b_pack = b.season > 0 && b.episode == 0;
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
pub fn lang_markup(language: &str) -> String {
    let escaped = language
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let dark = adw::StyleManager::default().is_dark();
    let color = match normalize_lang(language).as_str() {
        // (dark_theme — lighter, light_theme — darker)
        "srpski" => Some(if dark { "#33d17a" } else { "#1a6e47" }),
        "cirilica" => Some(if dark { "#f6d32d" } else { "#8a5e00" }),
        "hrvatski" => Some(if dark { "#62a0ea" } else { "#1a5fb4" }),
        "bosanski" => Some(if dark { "#ff9d3b" } else { "#a83800" }),
        "engleski" => Some(if dark { "#c061cb" } else { "#5e2d75" }),
        _ => None,
    };
    match color {
        Some(c) => format!("<span foreground=\"{}\" weight=\"bold\" size=\"larger\">{}</span>", c, escaped),
        None => escaped,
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
mod tests {
    use super::*;

    fn res(release: &str, title: &str) -> TitloviResult {
        TitloviResult {
            id: 1, media_type: 1, title: title.into(), language: "Srpski".into(),
            release: release.into(), season: 0, episode: 0, download_count: 0,
            rating: 0.0, year: 0, date: String::new(),
        }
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
