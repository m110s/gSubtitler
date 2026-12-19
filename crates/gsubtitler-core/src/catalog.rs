//! Languages and subtitle encodings — the single source of truth.
//!
//! Settings store only identifiers:
//!   - language: BCP 47 tag ("sr", "sr-Latn", "en", "pt-BR", ...)
//!   - encoding: lowercase name ("cp1250", "utf-8", "iso-8859-2", ...)
//!
//! Display text ("Serbian (Latin)", "Windows-1250 (Central European)") is computed
//! here and never stored. The language and encoding lists in Preferences are
//! ordered: the order is the order in menus and search ranking, the first entry
//! is the default / fallback.
//!
//! Ported from mkv-processor (same tags, same encoding ids), limited to the
//! encodings `encoding_rs` can read and write.

#[derive(Debug)]
pub struct Language {
    /// BCP 47 tag — what is stored
    pub tag: &'static str,
    /// ISO 639-2/B code — for searching ("srp", "ger")
    pub iso639_2: &'static str,
    /// English name for display
    pub name: &'static str,
}

#[derive(Debug)]
pub struct Encoding {
    /// Stored id
    pub id: &'static str,
    /// Display name
    pub label: &'static str,
    /// Other names (detectors, old settings, searching)
    pub aliases: &'static [&'static str],
    /// `encoding_rs` label used for decoding / encoding
    rs: &'static str,
}

// ── Defaults ────────────────────────────────────────────────────────────────

pub const DEFAULT_LANGUAGES: &[&str] = &["sr", "hr", "bs", "en"];
pub const DEFAULT_SUBTITLE_ENCODINGS: &[&str] = &["cp1250", "utf-8", "cp1251", "iso-8859-2"];

// ── Languages ───────────────────────────────────────────────────────────────

/// ISO 639-2/T → ISO 639-2/B
const ISO639_2_T_TO_B: &[(&str, &str)] = &[
    ("sqi", "alb"), ("hye", "arm"), ("eus", "baq"), ("mya", "bur"), ("zho", "chi"),
    ("ces", "cze"), ("nld", "dut"), ("fra", "fre"), ("kat", "geo"), ("deu", "ger"),
    ("ell", "gre"), ("isl", "ice"), ("mkd", "mac"), ("mri", "mao"), ("msa", "may"),
    ("fas", "per"), ("ron", "rum"), ("slk", "slo"), ("bod", "tib"), ("cym", "wel"),
];

/// Find a language by any known code: BCP 47 tag, ISO 639-1, ISO 639-2/B or /T.
/// An unknown tag with subtags ("sr-Latn-RS") is not reduced to its primary
/// language — `language_name()` has that fallback.
pub fn find_language(code: &str) -> Option<&'static Language> {
    let code = code.trim();
    if code.is_empty() {
        return None;
    }
    if let Some(l) = LANGUAGES.iter().find(|l| l.tag.eq_ignore_ascii_case(code)) {
        return Some(l);
    }
    if code.len() == 3 && !code.contains('-') {
        let lower = code.to_ascii_lowercase();
        let b = ISO639_2_T_TO_B
            .iter()
            .find(|(t, _)| *t == lower)
            .map(|(_, b)| *b)
            .unwrap_or(lower.as_str());
        // Only plain entries (no region/script): "srp" → "sr", not "sr-Latn"
        return LANGUAGES.iter().find(|l| l.iso639_2 == b && !l.tag.contains('-'));
    }
    None
}

/// Name from the full ISO 639-3 list (~8000 codes) — for custom tags that are
/// not in the main catalog ("yue" → "Yue Chinese", "hbs" → "Serbo-Croatian").
fn iso639_3_name(code: &str) -> Option<&'static str> {
    let code = code.to_ascii_lowercase();
    if code.len() != 3 {
        return None;
    }
    crate::catalog_iso639_3::ISO639_3
        .lines()
        .find_map(|line| line.split_once('|').filter(|(c, _)| *c == code).map(|(_, n)| n))
}

/// Primary language subtag ("sr-Latn" → "sr")
pub fn primary_subtag(tag: &str) -> &str {
    tag.split('-').next().unwrap_or(tag)
}

/// Display name; unknown tags fall back to the primary subtag, then to the tag itself.
pub fn language_name(code: &str) -> String {
    if let Some(l) = find_language(code) {
        return l.name.to_string();
    }
    if let Some(l) = find_language(primary_subtag(code)) {
        return format!("{} ({})", l.name, code);
    }
    if let Some(name) = iso639_3_name(primary_subtag(code)) {
        return if code.contains('-') { format!("{} ({})", name, code) } else { name.to_string() };
    }
    code.to_string()
}

/// Normalize any code to the catalog's canonical BCP 47 tag (if it is in the catalog).
pub fn normalize_language(code: &str) -> Option<String> {
    find_language(code).map(|l| l.tag.to_string())
}

/// Validate and canonicalize a user-typed BCP 47 tag ("SR-latn-rs" → "sr-Latn-RS").
/// The primary subtag must be a known ISO 639-1 language or exist in ISO 639-2/3.
/// Supported: language[-script][-region][-variants].
pub fn canonicalize_tag(input: &str) -> Option<String> {
    let input = input.trim();
    let mut parts = input.split('-');
    let primary = parts.next()?;
    if !(2..=3).contains(&primary.len()) || !primary.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let primary = primary.to_ascii_lowercase();
    let primary = if primary.len() == 2 {
        find_language(&primary)?.tag.to_string()
    } else if let Some(l) = find_language(&primary).filter(|l| !l.tag.contains('-')) {
        // T → B codes and 639-2 reduce to 639-1 when it exists ("deu" → "de")
        l.tag.to_string()
    } else {
        iso639_3_name(&primary)?;
        primary
    };

    let mut out = vec![primary];
    for (i, sub) in parts.enumerate() {
        if sub.is_empty() || sub.len() > 8 || !sub.chars().all(|c| c.is_ascii_alphanumeric()) {
            return None;
        }
        let canon = match sub.len() {
            // script: Latn, Cyrl, Hans (only right after the language)
            4 if i == 0 && sub.chars().all(|c| c.is_ascii_alphabetic()) => {
                let mut c = sub.to_ascii_lowercase();
                c[..1].make_ascii_uppercase();
                c
            }
            // region: RS, BR or a UN M.49 code (419)
            2 if sub.chars().all(|c| c.is_ascii_alphabetic()) => sub.to_ascii_uppercase(),
            3 if sub.chars().all(|c| c.is_ascii_digit()) => sub.to_string(),
            // variants: 5–8 characters, or 4 starting with a digit
            5..=8 => sub.to_ascii_lowercase(),
            4 if sub.starts_with(|c: char| c.is_ascii_digit()) => sub.to_ascii_lowercase(),
            _ => return None,
        };
        out.push(canon);
    }
    Some(out.join("-"))
}

/// Clean up a stored language list: canonical tags, no duplicates, never empty.
pub fn sanitize_languages(ids: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        let Some(tag) = normalize_language(id).or_else(|| canonicalize_tag(id)) else { continue };
        if !out.iter().any(|x| x.eq_ignore_ascii_case(&tag)) {
            out.push(tag);
        }
    }
    if out.is_empty() {
        out = DEFAULT_LANGUAGES.iter().map(|s| s.to_string()).collect();
    }
    out
}

// ── Subtitle services ───────────────────────────────────────────────────────

/// OpenSubtitles language code for a tag (their list is ISO 639-1 plus a few
/// regional codes). `None` = the service has no such language.
pub fn opensubtitles_code(tag: &str) -> Option<String> {
    let special = match tag.to_ascii_lowercase().as_str() {
        "cnr" => Some("me"),
        "pt" | "pt-pt" => Some("pt-pt"),
        "pt-br" => Some("pt-br"),
        "zh" | "zh-hans" | "zh-cn" => Some("zh-cn"),
        "zh-hant" | "zh-tw" | "zh-hk" | "yue" => Some("zh-tw"),
        "es-419" => Some("ea"),
        _ => None,
    };
    if let Some(code) = special {
        return Some(code.to_string());
    }
    let primary = primary_subtag(tag).to_ascii_lowercase();
    (primary.len() == 2).then_some(primary)
}

/// OpenSubtitles codes for the whole list, in order, without duplicates
/// ("sr-Latn" and "sr-Cyrl" are both "sr" there).
pub fn opensubtitles_codes(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for code in tags.iter().filter_map(|t| opensubtitles_code(t)) {
        if !out.contains(&code) {
            out.push(code);
        }
    }
    out
}

/// OpenSubtitles code → tag (migration of the old "sr,hr,en" setting).
fn from_opensubtitles_code(code: &str) -> Option<String> {
    let special = match code.trim().to_ascii_lowercase().as_str() {
        "me" => Some("cnr"),
        "pt-pt" => Some("pt-PT"),
        "pt-br" | "pb" => Some("pt-BR"),
        "zh-cn" => Some("zh-Hans"),
        "zh-tw" => Some("zh-Hant"),
        "ea" => Some("es-419"),
        _ => None,
    };
    match special {
        Some(tag) => Some(tag.to_string()),
        None => normalize_language(code),
    }
}

/// Titlovi.com language names for a tag. The site has only these languages;
/// Serbian Latin and Cyrillic are separate there ("Srpski", "Cirilica").
pub fn titlovi_names(tag: &str) -> &'static [&'static str] {
    match tag.to_ascii_lowercase().as_str() {
        "sr-cyrl" => &["Cirilica"],
        "sr-latn" => &["Srpski"],
        _ => match primary_subtag(tag).to_ascii_lowercase().as_str() {
            "sr" => &["Srpski", "Cirilica"],
            "hr" => &["Hrvatski"],
            "bs" => &["Bosanski"],
            "cnr" => &["Crnogorski"],
            "sl" => &["Slovenski"],
            "mk" => &["Makedonski"],
            "en" => &["Engleski"],
            _ => &[],
        },
    }
}

/// Titlovi names for the whole list, in order, without duplicates.
pub fn titlovi_names_for(tags: &[String]) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for name in tags.iter().flat_map(|t| titlovi_names(t).iter().copied()) {
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// Titlovi name → tag (migration of the old "Srpski|Hrvatski" setting).
fn from_titlovi_name(name: &str) -> Option<&'static str> {
    match name.trim().to_lowercase().as_str() {
        "srpski" | "cirilica" | "ćirilica" => Some("sr"),
        "hrvatski" => Some("hr"),
        "bosanski" => Some("bs"),
        "crnogorski" => Some("cnr"),
        "slovenski" => Some("sl"),
        "makedonski" => Some("mk"),
        "engleski" => Some("en"),
        _ => None,
    }
}

/// One language list from the two old per-service settings: OpenSubtitles order
/// first, then Titlovi languages that were not in it.
pub fn migrate_language_lists(opensubtitles: &str, titlovi: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |tag: String| {
        if !out.iter().any(|x| x.eq_ignore_ascii_case(&tag)) {
            out.push(tag);
        }
    };
    for code in opensubtitles.split([',', ' ', ';']).filter(|s| !s.trim().is_empty()) {
        if let Some(tag) = from_opensubtitles_code(code) {
            push(tag);
        }
    }
    for name in titlovi.split('|') {
        if let Some(tag) = from_titlovi_name(name) {
            push(tag.to_string());
        }
    }
    sanitize_languages(&out)
}

// ── Letters per language (encoding detection) ───────────────────────────────

/// Non-ASCII letters used by Latin-script languages. Encoding detection uses them
/// to tell e.g. Windows-1250 "čovek" from the same bytes read as Windows-1252
/// ("èovek") — both are "valid Latin", only one fits the configured languages.
const LATIN_LETTERS: &[(&str, &str)] = &[
    ("sr", "čćđšž"), ("hr", "čćđšž"), ("bs", "čćđšž"), ("cnr", "čćđšžśź"), ("sh", "čćđšž"),
    ("hbs", "čćđšž"), ("sl", "čšžćđ"), ("cs", "áčďéěíňóřšťúůýž"), ("sk", "áäčďéíĺľňóôŕšťúýž"),
    ("pl", "ąćęłńóśźż"), ("hu", "áéíóöőúüű"), ("ro", "ăâîșțşţ"), ("de", "äöüß"),
    ("fr", "àâæçéèêëîïôœùûüÿ"), ("es", "áéíñóúü"), ("it", "àèéìíîòóùú"), ("pt", "áâãàçéêíóôõú"),
    ("ca", "àçèéíïòóúü"), ("nl", "éëïóöü"), ("sv", "åäö"), ("da", "æøå"), ("no", "æøå"),
    ("nb", "æøå"), ("nn", "æøå"), ("fi", "äöå"), ("et", "äöõüšž"), ("lv", "āčēģīķļņšūž"),
    ("lt", "ąčęėįšųūž"), ("tr", "çğıöşüâî"), ("sq", "çë"), ("is", "áðéíóúýþæö"),
    ("ga", "áéíóú"), ("en", ""), ("id", ""), ("ms", ""), ("sw", ""),
];

/// Languages written in other scripts — they add nothing to the Latin letter set.
const NON_LATIN: &[&str] = &[
    "ru", "uk", "be", "bg", "mk", "el", "he", "yi", "ar", "fa", "ur", "hi", "bn", "th",
    "ja", "zh", "yue", "ko", "ka", "hy", "kk", "ky", "mn", "tg", "ta", "te", "ml", "kn",
];

/// Non-ASCII Latin letters expected for the configured languages (lower + upper case).
/// `None` = a Latin-script language we have no table for — allow any Latin letter.
pub fn expected_latin_letters(tags: &[String]) -> Option<String> {
    let mut letters = String::new();
    for tag in tags {
        // Serbian etc. in Cyrillic script: no Latin letters
        if tag.to_ascii_lowercase().ends_with("-cyrl") {
            continue;
        }
        let primary = primary_subtag(tag).to_ascii_lowercase();
        if NON_LATIN.contains(&primary.as_str()) {
            continue;
        }
        let (_, set) = LATIN_LETTERS.iter().find(|(l, _)| *l == primary)?;
        for c in set.chars() {
            if !letters.contains(c) {
                letters.push(c);
                letters.extend(c.to_uppercase());
            }
        }
    }
    Some(letters)
}

// ── Encodings ───────────────────────────────────────────────────────────────

macro_rules! enc {
    ($id:expr, $label:expr, $rs:expr, [$($a:expr),*]) => {
        Encoding { id: $id, label: $label, rs: $rs, aliases: &[$($a),*] }
    };
}

pub static ENCODINGS: &[Encoding] = &[
    enc!("utf-8", "UTF-8", "utf-8", ["utf8", "ascii", "us-ascii"]),
    enc!("utf-16le", "UTF-16 LE", "utf-16le", ["utf16le", "utf-16", "utf16", "ucs-2"]),
    enc!("utf-16be", "UTF-16 BE", "utf-16be", ["utf16be"]),
    enc!("cp1250", "Windows-1250 (Central European)", "windows-1250", ["windows-1250", "win1250", "x-cp1250"]),
    enc!("cp1251", "Windows-1251 (Cyrillic)", "windows-1251", ["windows-1251", "win1251", "x-cp1251"]),
    enc!("cp1252", "Windows-1252 (Western)", "windows-1252",
        ["windows-1252", "win1252", "iso-8859-1", "iso8859-1", "latin1", "latin-1"]),
    enc!("cp1253", "Windows-1253 (Greek)", "windows-1253", ["windows-1253"]),
    enc!("cp1254", "Windows-1254 (Turkish)", "windows-1254", ["windows-1254", "iso-8859-9", "iso8859-9", "latin5"]),
    enc!("cp1255", "Windows-1255 (Hebrew)", "windows-1255", ["windows-1255"]),
    enc!("cp1256", "Windows-1256 (Arabic)", "windows-1256", ["windows-1256"]),
    enc!("cp1257", "Windows-1257 (Baltic)", "windows-1257", ["windows-1257"]),
    enc!("cp1258", "Windows-1258 (Vietnamese)", "windows-1258", ["windows-1258"]),
    enc!("cp874", "Windows-874 (Thai)", "windows-874", ["windows-874", "tis-620", "iso-8859-11"]),
    enc!("iso-8859-2", "ISO-8859-2 (Latin-2)", "iso-8859-2", ["iso8859-2", "latin2", "latin-2"]),
    enc!("iso-8859-3", "ISO-8859-3 (Latin-3)", "iso-8859-3", ["iso8859-3", "latin3"]),
    enc!("iso-8859-4", "ISO-8859-4 (Baltic)", "iso-8859-4", ["iso8859-4", "latin4"]),
    enc!("iso-8859-5", "ISO-8859-5 (Cyrillic)", "iso-8859-5", ["iso8859-5"]),
    enc!("iso-8859-6", "ISO-8859-6 (Arabic)", "iso-8859-6", ["iso8859-6"]),
    enc!("iso-8859-7", "ISO-8859-7 (Greek)", "iso-8859-7", ["iso8859-7"]),
    enc!("iso-8859-8", "ISO-8859-8 (Hebrew)", "iso-8859-8", ["iso8859-8"]),
    enc!("iso-8859-10", "ISO-8859-10 (Nordic)", "iso-8859-10", ["iso8859-10", "latin6"]),
    enc!("iso-8859-13", "ISO-8859-13 (Baltic)", "iso-8859-13", ["iso8859-13", "latin7"]),
    enc!("iso-8859-14", "ISO-8859-14 (Celtic)", "iso-8859-14", ["iso8859-14", "latin8"]),
    enc!("iso-8859-15", "ISO-8859-15 (Latin-9)", "iso-8859-15", ["iso8859-15", "latin9"]),
    enc!("iso-8859-16", "ISO-8859-16 (South-Eastern European)", "iso-8859-16", ["iso8859-16", "latin10"]),
    enc!("koi8-r", "KOI8-R (Russian)", "koi8-r", ["koi8r"]),
    enc!("koi8-u", "KOI8-U (Ukrainian)", "koi8-u", ["koi8u"]),
    enc!("cp866", "DOS-866 (Cyrillic)", "ibm866", ["ibm866", "866"]),
    enc!("macintosh", "Mac Roman", "macintosh", ["mac", "macroman", "x-mac-roman"]),
    enc!("x-mac-cyrillic", "Mac Cyrillic", "x-mac-cyrillic", ["maccyrillic"]),
    enc!("gb18030", "GB18030 (Chinese Simplified)", "gb18030", ["gbk", "gb2312", "cp936"]),
    enc!("big5", "Big5 (Chinese Traditional)", "big5", ["big5-hkscs", "cp950"]),
    enc!("shift_jis", "Shift JIS (Japanese)", "shift_jis", ["shift-jis", "sjis", "cp932", "ms_kanji"]),
    enc!("euc-jp", "EUC-JP (Japanese)", "euc-jp", ["eucjp"]),
    enc!("iso-2022-jp", "ISO-2022-JP (Japanese)", "iso-2022-jp", ["jis"]),
    enc!("euc-kr", "EUC-KR (Korean)", "euc-kr", ["cp949", "uhc"]),
];

/// Find an encoding by id or alias (case-insensitive).
pub fn find_encoding(name: &str) -> Option<&'static Encoding> {
    let n = name.trim().to_ascii_lowercase();
    ENCODINGS.iter().find(|e| e.id == n || e.aliases.iter().any(|a| *a == n))
}

/// Canonical id; unknown names stay as they are (lowercase).
pub fn normalize_encoding(name: &str) -> String {
    find_encoding(name)
        .map(|e| e.id.to_string())
        .unwrap_or_else(|| name.trim().to_ascii_lowercase())
}

/// Full name ("Windows-1250 (Central European)")
pub fn encoding_label(id: &str) -> String {
    match find_encoding(id) {
        Some(e) => e.label.to_string(),
        None => id.to_uppercase(),
    }
}

/// Short name for status bars ("Windows-1250")
pub fn encoding_short_label(id: &str) -> String {
    let label = encoding_label(id);
    match label.split_once(" (") {
        Some((short, _)) => short.to_string(),
        None => label,
    }
}

/// `encoding_rs` codec for an id/alias; unknown → UTF-8.
pub fn encoding_rs_for(id: &str) -> &'static encoding_rs::Encoding {
    find_encoding(id)
        .and_then(|e| encoding_rs::Encoding::for_label(e.rs.as_bytes()))
        .unwrap_or(encoding_rs::UTF_8)
}

/// Clean up a stored encoding list: canonical known ids, no duplicates, never empty.
pub fn sanitize_encodings(ids: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        if let Some(e) = find_encoding(id) {
            if !out.iter().any(|x| x == e.id) {
                out.push(e.id.to_string());
            }
        }
    }
    if out.is_empty() {
        out = DEFAULT_SUBTITLE_ENCODINGS.iter().map(|s| s.to_string()).collect();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn language_lookup() {
        assert_eq!(find_language("srp").unwrap().tag, "sr");
        assert_eq!(find_language("sr-latn").unwrap().tag, "sr-Latn");
        assert_eq!(find_language("deu").unwrap().tag, "de");
        assert_eq!(find_language("cnr").unwrap().tag, "cnr");
        assert!(find_language("xx-Yyyy").is_none());
    }

    #[test]
    fn custom_tags() {
        assert_eq!(canonicalize_tag("SR-latn-rs").as_deref(), Some("sr-Latn-RS"));
        assert_eq!(canonicalize_tag("es-419").as_deref(), Some("es-419"));
        assert_eq!(canonicalize_tag("deu-CH").as_deref(), Some("de-CH"));
        assert_eq!(canonicalize_tag("xx"), None);
        assert_eq!(canonicalize_tag("xyz"), None);
        assert_eq!(language_name("hbs"), "Serbo-Croatian");
        assert_eq!(canonicalize_tag("serbian"), None);
    }

    #[test]
    fn unique_tags() {
        let mut tags: Vec<_> = LANGUAGES.iter().map(|l| l.tag.to_ascii_lowercase()).collect();
        tags.sort();
        let n = tags.len();
        tags.dedup();
        assert_eq!(n, tags.len());
    }

    #[test]
    fn services() {
        let tags = v(&["sr-Latn", "sr-Cyrl", "cnr", "pt-BR", "zh-Hant", "en-GB", "de-CH"]);
        assert_eq!(opensubtitles_codes(&tags), ["sr", "me", "pt-br", "zh-tw", "en", "de"]);
        assert_eq!(titlovi_names_for(&v(&["sr", "hr", "bs", "en"])),
            ["Srpski", "Cirilica", "Hrvatski", "Bosanski", "Engleski"]);
        assert_eq!(titlovi_names_for(&v(&["sr-Cyrl", "de"])), ["Cirilica"]);
    }

    #[test]
    fn migration() {
        assert_eq!(
            migrate_language_lists("sr,hr,en", "Srpski|Cirilica|Hrvatski|Bosanski|Engleski"),
            ["sr", "hr", "en", "bs"]
        );
        assert_eq!(migrate_language_lists("me, pt-br", ""), ["cnr", "pt-BR"]);
        assert_eq!(migrate_language_lists("", ""), ["sr", "hr", "bs", "en"]);
    }

    #[test]
    fn encodings() {
        assert_eq!(normalize_encoding("WINDOWS-1250"), "cp1250");
        assert_eq!(normalize_encoding("Windows-1250"), "cp1250");
        assert_eq!(normalize_encoding("ISO8859-2"), "iso-8859-2");
        assert_eq!(normalize_encoding("latin1"), "cp1252");
        assert_eq!(encoding_short_label("cp1251"), "Windows-1251");
        assert_eq!(encoding_short_label("utf-8"), "UTF-8");
        for e in ENCODINGS {
            assert!(encoding_rs::Encoding::for_label(e.rs.as_bytes()).is_some(), "{}", e.id);
        }
        assert_eq!(sanitize_encodings(&v(&["UTF-8", "utf8", "nonsense"])), ["utf-8"]);
    }

    #[test]
    fn latin_letters() {
        let l = expected_latin_letters(&v(&["sr", "en", "ru"])).unwrap();
        assert!(l.contains('č') && l.contains('Ž') && !l.contains('è'));
        assert!(expected_latin_letters(&v(&["sr", "vi"])).is_none());
        assert_eq!(expected_latin_letters(&v(&["sr-Cyrl"])).as_deref(), Some(""));
    }
}

// GENERATED from `mkvmerge --list-languages` (ISO 639-1 languages) plus hand-added
// regional/script variants. (BCP 47 tag, ISO 639-2/B code, English name)
pub static LANGUAGES: &[Language] = &[
    Language { tag: "ab", iso639_2: "abk", name: "Abkhazian" },
    Language { tag: "aa", iso639_2: "aar", name: "Afar" },
    Language { tag: "af", iso639_2: "afr", name: "Afrikaans" },
    Language { tag: "ak", iso639_2: "aka", name: "Akan" },
    Language { tag: "sq", iso639_2: "alb", name: "Albanian" },
    Language { tag: "am", iso639_2: "amh", name: "Amharic" },
    Language { tag: "ar", iso639_2: "ara", name: "Arabic" },
    Language { tag: "an", iso639_2: "arg", name: "Aragonese" },
    Language { tag: "hy", iso639_2: "arm", name: "Armenian" },
    Language { tag: "as", iso639_2: "asm", name: "Assamese" },
    Language { tag: "av", iso639_2: "ava", name: "Avaric" },
    Language { tag: "ae", iso639_2: "ave", name: "Avestan" },
    Language { tag: "ay", iso639_2: "aym", name: "Aymara" },
    Language { tag: "az", iso639_2: "aze", name: "Azerbaijani" },
    Language { tag: "bm", iso639_2: "bam", name: "Bambara" },
    Language { tag: "ba", iso639_2: "bak", name: "Bashkir" },
    Language { tag: "eu", iso639_2: "baq", name: "Basque" },
    Language { tag: "be", iso639_2: "bel", name: "Belarusian" },
    Language { tag: "bn", iso639_2: "ben", name: "Bengali" },
    Language { tag: "bi", iso639_2: "bis", name: "Bislama" },
    Language { tag: "bs", iso639_2: "bos", name: "Bosnian" },
    Language { tag: "br", iso639_2: "bre", name: "Breton" },
    Language { tag: "bg", iso639_2: "bul", name: "Bulgarian" },
    Language { tag: "my", iso639_2: "bur", name: "Burmese" },
    Language { tag: "ca", iso639_2: "cat", name: "Catalan" },
    Language { tag: "ch", iso639_2: "cha", name: "Chamorro" },
    Language { tag: "ce", iso639_2: "che", name: "Chechen" },
    Language { tag: "zh", iso639_2: "chi", name: "Chinese" },
    Language { tag: "cu", iso639_2: "chu", name: "Church Slavonic" },
    Language { tag: "cv", iso639_2: "chv", name: "Chuvash" },
    Language { tag: "kw", iso639_2: "cor", name: "Cornish" },
    Language { tag: "co", iso639_2: "cos", name: "Corsican" },
    Language { tag: "cr", iso639_2: "cre", name: "Cree" },
    Language { tag: "hr", iso639_2: "hrv", name: "Croatian" },
    Language { tag: "cs", iso639_2: "cze", name: "Czech" },
    Language { tag: "da", iso639_2: "dan", name: "Danish" },
    Language { tag: "dv", iso639_2: "div", name: "Dhivehi" },
    Language { tag: "nl", iso639_2: "dut", name: "Dutch" },
    Language { tag: "dz", iso639_2: "dzo", name: "Dzongkha" },
    Language { tag: "en", iso639_2: "eng", name: "English" },
    Language { tag: "eo", iso639_2: "epo", name: "Esperanto" },
    Language { tag: "et", iso639_2: "est", name: "Estonian" },
    Language { tag: "ee", iso639_2: "ewe", name: "Ewe" },
    Language { tag: "fo", iso639_2: "fao", name: "Faroese" },
    Language { tag: "fj", iso639_2: "fij", name: "Fijian" },
    Language { tag: "fi", iso639_2: "fin", name: "Finnish" },
    Language { tag: "fr", iso639_2: "fre", name: "French" },
    Language { tag: "ff", iso639_2: "ful", name: "Fulah" },
    Language { tag: "gl", iso639_2: "glg", name: "Galician" },
    Language { tag: "lg", iso639_2: "lug", name: "Ganda" },
    Language { tag: "ka", iso639_2: "geo", name: "Georgian" },
    Language { tag: "de", iso639_2: "ger", name: "German" },
    Language { tag: "el", iso639_2: "gre", name: "Greek" },
    Language { tag: "gn", iso639_2: "grn", name: "Guarani" },
    Language { tag: "gu", iso639_2: "guj", name: "Gujarati" },
    Language { tag: "ht", iso639_2: "hat", name: "Haitian Creole" },
    Language { tag: "ha", iso639_2: "hau", name: "Hausa" },
    Language { tag: "he", iso639_2: "heb", name: "Hebrew" },
    Language { tag: "hz", iso639_2: "her", name: "Herero" },
    Language { tag: "hi", iso639_2: "hin", name: "Hindi" },
    Language { tag: "ho", iso639_2: "hmo", name: "Hiri Motu" },
    Language { tag: "hu", iso639_2: "hun", name: "Hungarian" },
    Language { tag: "is", iso639_2: "ice", name: "Icelandic" },
    Language { tag: "io", iso639_2: "ido", name: "Ido" },
    Language { tag: "ig", iso639_2: "ibo", name: "Igbo" },
    Language { tag: "id", iso639_2: "ind", name: "Indonesian" },
    Language { tag: "ia", iso639_2: "ina", name: "Interlingua" },
    Language { tag: "ie", iso639_2: "ile", name: "Interlingue" },
    Language { tag: "iu", iso639_2: "iku", name: "Inuktitut" },
    Language { tag: "ik", iso639_2: "ipk", name: "Inupiaq" },
    Language { tag: "ga", iso639_2: "gle", name: "Irish" },
    Language { tag: "it", iso639_2: "ita", name: "Italian" },
    Language { tag: "ja", iso639_2: "jpn", name: "Japanese" },
    Language { tag: "jv", iso639_2: "jav", name: "Javanese" },
    Language { tag: "kl", iso639_2: "kal", name: "Kalaallisut" },
    Language { tag: "kn", iso639_2: "kan", name: "Kannada" },
    Language { tag: "kr", iso639_2: "kau", name: "Kanuri" },
    Language { tag: "ks", iso639_2: "kas", name: "Kashmiri" },
    Language { tag: "kk", iso639_2: "kaz", name: "Kazakh" },
    Language { tag: "km", iso639_2: "khm", name: "Khmer" },
    Language { tag: "ki", iso639_2: "kik", name: "Kikuyu" },
    Language { tag: "rw", iso639_2: "kin", name: "Kinyarwanda" },
    Language { tag: "ky", iso639_2: "kir", name: "Kyrgyz" },
    Language { tag: "kv", iso639_2: "kom", name: "Komi" },
    Language { tag: "kg", iso639_2: "kon", name: "Kongo" },
    Language { tag: "ko", iso639_2: "kor", name: "Korean" },
    Language { tag: "kj", iso639_2: "kua", name: "Kuanyama" },
    Language { tag: "ku", iso639_2: "kur", name: "Kurdish" },
    Language { tag: "lo", iso639_2: "lao", name: "Lao" },
    Language { tag: "la", iso639_2: "lat", name: "Latin" },
    Language { tag: "lv", iso639_2: "lav", name: "Latvian" },
    Language { tag: "li", iso639_2: "lim", name: "Limburgish" },
    Language { tag: "ln", iso639_2: "lin", name: "Lingala" },
    Language { tag: "lt", iso639_2: "lit", name: "Lithuanian" },
    Language { tag: "lu", iso639_2: "lub", name: "Luba-Katanga" },
    Language { tag: "lb", iso639_2: "ltz", name: "Luxembourgish" },
    Language { tag: "mk", iso639_2: "mac", name: "Macedonian" },
    Language { tag: "mg", iso639_2: "mlg", name: "Malagasy" },
    Language { tag: "ms", iso639_2: "may", name: "Malay" },
    Language { tag: "ml", iso639_2: "mal", name: "Malayalam" },
    Language { tag: "mt", iso639_2: "mlt", name: "Maltese" },
    Language { tag: "gv", iso639_2: "glv", name: "Manx" },
    Language { tag: "mi", iso639_2: "mao", name: "Maori" },
    Language { tag: "mr", iso639_2: "mar", name: "Marathi" },
    Language { tag: "mh", iso639_2: "mah", name: "Marshallese" },
    Language { tag: "mn", iso639_2: "mon", name: "Mongolian" },
    Language { tag: "na", iso639_2: "nau", name: "Nauru" },
    Language { tag: "nv", iso639_2: "nav", name: "Navajo" },
    Language { tag: "ng", iso639_2: "ndo", name: "Ndonga" },
    Language { tag: "ne", iso639_2: "nep", name: "Nepali" },
    Language { tag: "nd", iso639_2: "nde", name: "North Ndebele" },
    Language { tag: "se", iso639_2: "sme", name: "Northern Sami" },
    Language { tag: "nb", iso639_2: "nob", name: "Norwegian Bokmål" },
    Language { tag: "nn", iso639_2: "nno", name: "Norwegian Nynorsk" },
    Language { tag: "no", iso639_2: "nor", name: "Norwegian" },
    Language { tag: "ny", iso639_2: "nya", name: "Nyanja" },
    Language { tag: "oc", iso639_2: "oci", name: "Occitan" },
    Language { tag: "oj", iso639_2: "oji", name: "Ojibwa" },
    Language { tag: "or", iso639_2: "ori", name: "Odia" },
    Language { tag: "om", iso639_2: "orm", name: "Oromo" },
    Language { tag: "os", iso639_2: "oss", name: "Ossetian" },
    Language { tag: "pi", iso639_2: "pli", name: "Pali" },
    Language { tag: "pa", iso639_2: "pan", name: "Punjabi" },
    Language { tag: "fa", iso639_2: "per", name: "Persian" },
    Language { tag: "pl", iso639_2: "pol", name: "Polish" },
    Language { tag: "pt", iso639_2: "por", name: "Portuguese" },
    Language { tag: "ps", iso639_2: "pus", name: "Pashto" },
    Language { tag: "qu", iso639_2: "que", name: "Quechua" },
    Language { tag: "ro", iso639_2: "rum", name: "Romanian" },
    Language { tag: "rm", iso639_2: "roh", name: "Romansh" },
    Language { tag: "rn", iso639_2: "run", name: "Rundi" },
    Language { tag: "ru", iso639_2: "rus", name: "Russian" },
    Language { tag: "sm", iso639_2: "smo", name: "Samoan" },
    Language { tag: "sg", iso639_2: "sag", name: "Sango" },
    Language { tag: "sa", iso639_2: "san", name: "Sanskrit" },
    Language { tag: "sc", iso639_2: "srd", name: "Sardinian" },
    Language { tag: "gd", iso639_2: "gla", name: "Scottish Gaelic" },
    Language { tag: "sr", iso639_2: "srp", name: "Serbian" },
    Language { tag: "sn", iso639_2: "sna", name: "Shona" },
    Language { tag: "ii", iso639_2: "iii", name: "Sichuan Yi" },
    Language { tag: "sd", iso639_2: "snd", name: "Sindhi" },
    Language { tag: "si", iso639_2: "sin", name: "Sinhala" },
    Language { tag: "sk", iso639_2: "slo", name: "Slovak" },
    Language { tag: "sl", iso639_2: "slv", name: "Slovenian" },
    Language { tag: "so", iso639_2: "som", name: "Somali" },
    Language { tag: "nr", iso639_2: "nbl", name: "South Ndebele" },
    Language { tag: "st", iso639_2: "sot", name: "Southern Sotho" },
    Language { tag: "es", iso639_2: "spa", name: "Spanish" },
    Language { tag: "su", iso639_2: "sun", name: "Sundanese" },
    Language { tag: "sw", iso639_2: "swa", name: "Swahili" },
    Language { tag: "ss", iso639_2: "ssw", name: "Swati" },
    Language { tag: "sv", iso639_2: "swe", name: "Swedish" },
    Language { tag: "tl", iso639_2: "tgl", name: "Tagalog" },
    Language { tag: "ty", iso639_2: "tah", name: "Tahitian" },
    Language { tag: "tg", iso639_2: "tgk", name: "Tajik" },
    Language { tag: "ta", iso639_2: "tam", name: "Tamil" },
    Language { tag: "tt", iso639_2: "tat", name: "Tatar" },
    Language { tag: "te", iso639_2: "tel", name: "Telugu" },
    Language { tag: "th", iso639_2: "tha", name: "Thai" },
    Language { tag: "bo", iso639_2: "tib", name: "Tibetan" },
    Language { tag: "ti", iso639_2: "tir", name: "Tigrinya" },
    Language { tag: "to", iso639_2: "ton", name: "Tongan" },
    Language { tag: "ts", iso639_2: "tso", name: "Tsonga" },
    Language { tag: "tn", iso639_2: "tsn", name: "Tswana" },
    Language { tag: "tr", iso639_2: "tur", name: "Turkish" },
    Language { tag: "tk", iso639_2: "tuk", name: "Turkmen" },
    Language { tag: "tw", iso639_2: "twi", name: "Twi" },
    Language { tag: "ug", iso639_2: "uig", name: "Uyghur" },
    Language { tag: "uk", iso639_2: "ukr", name: "Ukrainian" },
    Language { tag: "ur", iso639_2: "urd", name: "Urdu" },
    Language { tag: "uz", iso639_2: "uzb", name: "Uzbek" },
    Language { tag: "ve", iso639_2: "ven", name: "Venda" },
    Language { tag: "vi", iso639_2: "vie", name: "Vietnamese" },
    Language { tag: "vo", iso639_2: "vol", name: "Volapük" },
    Language { tag: "wa", iso639_2: "wln", name: "Walloon" },
    Language { tag: "cy", iso639_2: "wel", name: "Welsh" },
    Language { tag: "fy", iso639_2: "fry", name: "Western Frisian" },
    Language { tag: "wo", iso639_2: "wol", name: "Wolof" },
    Language { tag: "xh", iso639_2: "xho", name: "Xhosa" },
    Language { tag: "yi", iso639_2: "yid", name: "Yiddish" },
    Language { tag: "yo", iso639_2: "yor", name: "Yoruba" },
    Language { tag: "za", iso639_2: "zha", name: "Zhuang" },
    Language { tag: "zu", iso639_2: "zul", name: "Zulu" },
    Language { tag: "sr-Latn", iso639_2: "srp", name: "Serbian (Latin)" },
    Language { tag: "sr-Cyrl", iso639_2: "srp", name: "Serbian (Cyrillic)" },
    Language { tag: "cnr", iso639_2: "cnr", name: "Montenegrin" },
    Language { tag: "en-US", iso639_2: "eng", name: "English (United States)" },
    Language { tag: "en-GB", iso639_2: "eng", name: "English (United Kingdom)" },
    Language { tag: "es-ES", iso639_2: "spa", name: "Spanish (Spain)" },
    Language { tag: "es-419", iso639_2: "spa", name: "Spanish (Latin America)" },
    Language { tag: "pt-PT", iso639_2: "por", name: "Portuguese (Portugal)" },
    Language { tag: "pt-BR", iso639_2: "por", name: "Portuguese (Brazil)" },
    Language { tag: "fr-CA", iso639_2: "fre", name: "French (Canada)" },
    Language { tag: "zh-Hans", iso639_2: "chi", name: "Chinese (Simplified)" },
    Language { tag: "zh-Hant", iso639_2: "chi", name: "Chinese (Traditional)" },
    Language { tag: "yue", iso639_2: "chi", name: "Cantonese" },
    Language { tag: "fil", iso639_2: "fil", name: "Filipino" },
];

// ── Preferences lists ───────────────────────────────────────────────────────

/// The two ordered lists in Preferences › Languages
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogKind {
    Language,
    SubtitleEncoding,
}

impl CatalogKind {
    /// The active list from Preferences
    pub fn configured_ids(self) -> Vec<String> {
        let s = crate::settings::SETTINGS.lock().unwrap();
        match self {
            CatalogKind::Language => s.languages.clone(),
            CatalogKind::SubtitleEncoding => s.subtitle_encodings.clone(),
        }
    }

    pub fn save_ids(self, ids: &[String]) {
        if let Ok(mut s) = crate::settings::SETTINGS.lock() {
            match self {
                CatalogKind::Language => s.languages = ids.to_vec(),
                CatalogKind::SubtitleEncoding => s.subtitle_encodings = ids.to_vec(),
            }
            s.save();
        }
    }

    /// Every id in the catalog
    pub fn all_ids(self) -> Vec<String> {
        match self {
            CatalogKind::Language => LANGUAGES.iter().map(|l| l.tag.to_string()).collect(),
            CatalogKind::SubtitleEncoding => {
                ENCODINGS.iter().map(|e| e.id.to_string()).collect()
            }
        }
    }

    /// The "Add" page also accepts a custom BCP 47 tag
    pub fn is_language(self) -> bool {
        self == CatalogKind::Language
    }

    /// Row title in Preferences ("Serbian (Latin)" / "Windows-1250 (Central European)")
    pub fn row_title(self, id: &str) -> String {
        match self {
            CatalogKind::SubtitleEncoding => encoding_label(id),
            CatalogKind::Language => language_name(id),
        }
    }

    /// Text searched on the "Add" page (name, id, other codes / aliases)
    pub fn search_haystack(self, id: &str) -> String {
        let extra = match self {
            CatalogKind::SubtitleEncoding => find_encoding(id)
                .map(|e| e.aliases.join(" "))
                .unwrap_or_default(),
            CatalogKind::Language => find_language(id)
                .map(|l| l.iso639_2.to_string())
                .unwrap_or_default(),
        };
        format!("{} {} {}", self.row_title(id), id, extra).to_lowercase()
    }
}
