use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// What the page with these is called
pub const PLACE: &str = if cfg!(windows) { "Settings" } else { "Preferences" };

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub enum ColorScheme {
    Light,
    #[default]
    Auto,
    Dark,
}

/// Preferences › General › Window layout (Linux); used from the next start of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WindowLayout {
    /// Tools on the left, video in the middle, subtitles on the right
    #[default]
    #[serde(alias = "VideoCenter")]
    Classic,
    /// The list next to the video and the tools (src/window/layout.rs)
    #[serde(alias = "SubtitlesCenter")]
    Compact,
}

/// Missing fields (older settings.json) get the value from `Default` — see also
/// `AppSettings::from_json_lenient` for invalid fields.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    // General
    pub color_scheme: ColorScheme,
    pub window_layout: WindowLayout,
    pub video_area_draggable: bool,
    pub show_subtitle_colors: bool,
    pub stats_font_size: u32,
    pub max_recent_files: u32,
    pub window_width: i32,
    pub window_height: i32,

    // VAD
    pub use_rnnoise: bool,
    /// Analyze the audio as soon as a video is open (otherwise on "Sync to Audio").
    pub analyze_on_open: bool,
    /// The large waveform (toggle L) instead of the normal one.
    pub waveform_large: bool,
    /// Position of the waveform's zoom slider (0 = 5 s … 7 = 1 h).
    pub waveform_zoom: u8,
    /// 0 = auto (use detected CPU thread count), >0 = manual override
    pub vad_threads: u32,

    // Video
    pub hwdec: String,
    pub video_sync: String,
    pub scale: String,
    pub seek_preview_delay_ms: u32,
    /// mpv `video-timing-offset` in milliseconds. mpv default is 60.
    /// 0 disables the pre-render buffer entirely — visibly improves sidebar
    /// slide animation smoothness on this widget tree, at the cost of less
    /// hitch absorption during render-callback spikes.
    #[serde(default = "default_video_timing_offset_ms")]
    pub video_timing_offset_ms: u32,

    // Subtitle download (OpenSubtitles + Titlovi): false = a downloaded subtitle
    // replaces an existing file with the same name automatically (default),
    // true = ask first.
    #[serde(default)]
    pub download_ask_overwrite: bool,

    /// Preferences › Languages: BCP 47 tags in order of preference — which
    /// subtitle languages are searched (OpenSubtitles, Titlovi) and how the
    /// results are sorted.
    pub languages: Vec<String>,
    /// Preferences › Languages: encodings offered for subtitle files. Detection
    /// chooses among them; the first one wins when it is not confident.
    pub subtitle_encodings: Vec<String>,

    // OpenSubtitles
    pub opensubtitles_api_key: String,
    /// Obsolete (moved to `languages` on load, then cleared).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub opensubtitles_languages: String,

    // OpenSubtitles — sorting & filtering
    #[serde(default = "default_true")]
    pub opensub_filter_by_title: bool,
    #[serde(default = "default_true")]
    pub opensub_sort_by_lang: bool,
    /// Obsolete ("First language" combo): moved to the front of
    /// `opensubtitles_languages` on load, then cleared.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub opensub_first_language: String,

    // Titlovi.com
    pub titlovi_username: String,
    pub titlovi_password: String,
    pub titlovi_token: String,
    pub titlovi_token_expires: i64, // Unix timestamp, 0 = no token
    pub titlovi_user_id: i64,
    /// Obsolete (moved to `languages` on load, then cleared).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub titlovi_languages: String,

    // Titlovi.com — sorting (3 ordered priorities, each independently toggleable)
    #[serde(default = "default_true")]
    pub titlovi_sort1_enabled: bool,
    #[serde(default = "default_sort1_mode")]
    pub titlovi_sort1_mode: String, // "season_pack" | "episode"
    #[serde(default = "default_true")]
    pub titlovi_sort2_enabled: bool,
    /// Obsolete ("First language" combo; the order of `languages` decides).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub titlovi_sort2_first_language: String,
    #[serde(default = "default_true")]
    pub titlovi_sort3_enabled: bool,
    #[serde(default = "default_sort3_mode")]
    pub titlovi_sort3_mode: String, // "date" | "rating" | "downloads"

    // QC
    pub max_chars_per_line: u32,
    pub min_subtitle_duration_ms: u32,
    pub max_subtitle_duration_ms: u32,

    // Rename panel default folder
    pub rename_default_folder: String,

    // Save As defaults
    pub save_as_format: String,
    pub save_as_encoding: String,
    pub save_as_line_ending: String,

    // Subtitle rendering (via mpv)
    pub sub_font: String,
    pub sub_font_size: u32,
    /// mpv `sub-scale` in percent (100 = 1.0). Multiplies sub-font-size for text subs and
    /// also scales ASS/SSA dialogue (sub-ass-override=scale, mpv default), unlike sub-font-size
    pub sub_scale: u32,
    pub sub_bold: bool,
    pub sub_italic: bool,
    pub sub_border_style: String,
    pub sub_border_size: f64,
    pub sub_shadow_offset: f64,
    pub sub_margin_y: u32,
}

fn default_true() -> bool { true }
fn default_sort1_mode() -> String { "season_pack".to_string() }
fn default_sort3_mode() -> String { "date".to_string() }
fn default_video_timing_offset_ms() -> u32 { 60 }

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            color_scheme: ColorScheme::Auto,
            window_layout: WindowLayout::Classic,
            video_area_draggable: false,
            show_subtitle_colors: true,
            stats_font_size: 20,
            max_recent_files: 10,
            window_width: 1430,
            window_height: 900,
            use_rnnoise: false,
            analyze_on_open: true,
            waveform_large: false,
            waveform_zoom: 1,
            vad_threads: 0,
            opensubtitles_api_key: String::new(),
            download_ask_overwrite: false,
            languages: crate::catalog::DEFAULT_LANGUAGES.iter().map(|s| s.to_string()).collect(),
            subtitle_encodings: crate::catalog::DEFAULT_SUBTITLE_ENCODINGS
                .iter()
                .map(|s| s.to_string())
                .collect(),
            opensubtitles_languages: String::new(),
            opensub_filter_by_title: true,
            opensub_sort_by_lang: true,
            opensub_first_language: String::new(),
            titlovi_username: String::new(),
            titlovi_password: String::new(),
            titlovi_token: String::new(),
            titlovi_token_expires: 0,
            titlovi_user_id: 0,
            titlovi_languages: String::new(),
            titlovi_sort1_enabled: true,
            titlovi_sort1_mode: "season_pack".to_string(),
            titlovi_sort2_enabled: true,
            titlovi_sort2_first_language: String::new(),
            titlovi_sort3_enabled: true,
            titlovi_sort3_mode: "date".to_string(),
            hwdec: "auto".to_string(),
            video_sync: "display-resample".to_string(),
            scale: "lanczos".to_string(),
            seek_preview_delay_ms: 500,
            video_timing_offset_ms: default_video_timing_offset_ms(),
            max_chars_per_line: 42,
            min_subtitle_duration_ms: 1000,
            max_subtitle_duration_ms: 6000,
            rename_default_folder: String::new(),
            save_as_format: "srt".to_string(),
            save_as_encoding: "cp1250".to_string(),
            save_as_line_ending: "CRLF".to_string(),
            sub_font: "Sans".to_string(),
            sub_font_size: 26,
            sub_scale: 100,
            sub_bold: false,
            sub_italic: false,
            sub_border_style: "outline-and-shadow".to_string(),
            sub_border_size: 1.5,
            sub_shadow_offset: 0.0,
            sub_margin_y: 10,
        }
    }
}

impl AppSettings {
    pub fn config_path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("gsubtitler")
            .join("settings.json")
    }

    /// Load settings without ever losing them silently:
    /// - missing fields → defaults (`#[serde(default)]`)
    /// - a field with a wrong type/value → only that field falls back to default
    /// - not valid JSON at all → defaults
    ///
    /// In the last two cases the original file is first copied to
    /// `settings.json.corrupt-<unix time>` (the next save overwrites it).
    pub fn load() -> Self {
        let path = Self::config_path();
        let Ok(content) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        let (mut settings, problem) = Self::from_json_lenient(&content);
        if let Some(problem) = problem {
            let backup = path.with_file_name(format!(
                "settings.json.corrupt-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0)
            ));
            let copied = std::fs::copy(&path, &backup).is_ok();
            let msg = format!(
                "[settings] {} — {}",
                problem,
                if copied {
                    format!("original saved as {}", backup.display())
                } else {
                    "backup copy failed".to_string()
                }
            );
            eprintln!("{msg}");
            app_log!("{msg}");
        }
        if settings.migrate() {
            settings.save();
        }
        settings
    }

    /// Bring older settings up to date. Returns true if anything changed.
    fn migrate(&mut self) -> bool {
        let before = serde_json::to_string(self).unwrap_or_default();
        if !self.opensub_first_language.is_empty() {
            self.migrate_opensub_first_language();
        }
        // Two per-service language settings → one list (Preferences › Languages).
        if !self.opensubtitles_languages.is_empty() || !self.titlovi_languages.is_empty() {
            self.languages = crate::catalog::migrate_language_lists(
                &self.opensubtitles_languages,
                &self.titlovi_languages,
            );
        }
        self.opensubtitles_languages.clear();
        self.titlovi_languages.clear();
        self.titlovi_sort2_first_language.clear();
        self.languages = crate::catalog::sanitize_languages(&self.languages);
        self.subtitle_encodings = crate::catalog::sanitize_encodings(&self.subtitle_encodings);
        // "Windows-1250" → "cp1250"
        self.save_as_encoding = crate::catalog::normalize_encoding(&self.save_as_encoding);
        if crate::catalog::find_encoding(&self.save_as_encoding).is_none() {
            self.save_as_encoding = self.subtitle_encodings[0].clone();
        }
        serde_json::to_string(self).unwrap_or_default() != before
    }

    /// Old "First language" setting → front of the OpenSubtitles language list.
    fn migrate_opensub_first_language(&mut self) {
        let first = self.opensub_first_language.trim().to_lowercase();
        let mut langs = crate::opensubtitles::normalize_languages(&self.opensubtitles_languages);
        if !first.is_empty() {
            langs.retain(|l| *l != first);
            langs.insert(0, first);
        }
        self.opensubtitles_languages = langs.join(",");
        self.opensub_first_language.clear();
    }

    /// Parse settings JSON leniently. Returns the settings and, if something had
    /// to be dropped, a description of the problem.
    pub fn from_json_lenient(content: &str) -> (Self, Option<String>) {
        let value: serde_json::Value = match serde_json::from_str(content) {
            Ok(v) => v,
            Err(e) => return (Self::default(), Some(format!("not valid JSON ({e}), using defaults"))),
        };
        if let Ok(settings) = serde_json::from_value::<Self>(value.clone()) {
            return (settings, None);
        }
        let Some(file_map) = value.as_object() else {
            return (Self::default(), Some("not a JSON object, using defaults".to_string()));
        };
        // Field by field on top of the defaults: keep every field that is valid.
        let serde_json::Value::Object(mut merged) =
            serde_json::to_value(Self::default()).unwrap_or_default()
        else {
            return (Self::default(), Some("internal error, using defaults".to_string()));
        };
        let mut dropped = Vec::new();
        for (key, val) in file_map {
            let mut candidate = merged.clone();
            candidate.insert(key.clone(), val.clone());
            if serde_json::from_value::<Self>(serde_json::Value::Object(candidate)).is_ok() {
                merged.insert(key.clone(), val.clone());
            } else {
                dropped.push(key.clone());
            }
        }
        let settings = serde_json::from_value(serde_json::Value::Object(merged))
            .unwrap_or_default();
        (settings, Some(format!("invalid field(s) reset to default: {}", dropped.join(", "))))
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = crate::utils::write_atomic(&path, json.as_bytes());
        }
    }

}

/// Global settings instance — loaded once at startup, updated on each pref change.
pub static SETTINGS: once_cell::sync::Lazy<std::sync::Mutex<AppSettings>> =
    once_cell::sync::Lazy::new(|| std::sync::Mutex::new(AppSettings::load()));

/// CPU thread count detected at startup. Used when vad_threads == 0 (auto).
pub static DETECTED_THREADS: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(4);

/// Returns the effective thread count: manual setting if >0, else DETECTED_THREADS.
pub fn effective_threads() -> usize {
    let manual = SETTINGS.lock().unwrap().vad_threads;
    if manual > 0 {
        manual as usize
    } else {
        DETECTED_THREADS.load(std::sync::atomic::Ordering::Relaxed) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opensub_first_language_moves_to_front() {
        let (mut s, _) = AppSettings::from_json_lenient(
            r#"{"opensubtitles_languages":"hr, en,sr","opensub_first_language":"sr"}"#,
        );
        s.migrate_opensub_first_language();
        assert_eq!(s.opensubtitles_languages, "sr,hr,en");
        assert!(s.opensub_first_language.is_empty());
        assert!(!serde_json::to_string(&s).unwrap().contains("opensub_first_language"));
    }

    #[test]
    fn old_language_settings_become_one_list() {
        let (mut s, _) = AppSettings::from_json_lenient(
            r#"{"opensubtitles_languages":"sr,hr,en","titlovi_languages":"Srpski|Cirilica|Hrvatski|Bosanski|Engleski",
                "titlovi_sort2_first_language":"Srpski","save_as_encoding":"Windows-1250"}"#,
        );
        assert!(s.migrate());
        assert_eq!(s.languages, ["sr", "hr", "en", "bs"]);
        assert_eq!(s.save_as_encoding, "cp1250");
        assert_eq!(s.subtitle_encodings, ["cp1250", "utf-8", "cp1251", "iso-8859-2"]);
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("opensubtitles_languages") && !json.contains("titlovi_languages"));
        assert!(!s.migrate(), "second run changes nothing");
        assert!(!AppSettings::default().clone().migrate());
    }

    #[test]
    fn missing_fields_get_defaults() {
        let (s, problem) = AppSettings::from_json_lenient(r#"{"hwdec": "vaapi"}"#);
        assert!(problem.is_none());
        assert_eq!(s.hwdec, "vaapi");
        assert_eq!(s.max_recent_files, AppSettings::default().max_recent_files);
    }

    #[test]
    fn invalid_field_only_that_one_resets() {
        let (s, problem) = AppSettings::from_json_lenient(
            r#"{"hwdec": "nvdec", "titlovi_username": "pera", "max_recent_files": "deset", "color_scheme": "Purple"}"#,
        );
        assert_eq!(s.hwdec, "nvdec");
        assert_eq!(s.titlovi_username, "pera");
        assert_eq!(s.max_recent_files, AppSettings::default().max_recent_files);
        assert_eq!(s.color_scheme, ColorScheme::Auto);
        let p = problem.unwrap();
        assert!(p.contains("max_recent_files") && p.contains("color_scheme"), "{p}");
    }

    #[test]
    fn broken_json_defaults_with_problem() {
        let (s, problem) = AppSettings::from_json_lenient(r#"{"hwdec": "vaapi", "#);
        assert!(problem.is_some());
        assert_eq!(s.hwdec, AppSettings::default().hwdec);
    }

    #[test]
    fn unknown_fields_ignored() {
        let (s, problem) = AppSettings::from_json_lenient(r#"{"hwdec": "vaapi", "removed_option": 5}"#);
        assert!(problem.is_none());
        assert_eq!(s.hwdec, "vaapi");
    }

    #[test]
    fn current_settings_roundtrip() {
        let json = serde_json::to_string(&AppSettings::default()).unwrap();
        let (_, problem) = AppSettings::from_json_lenient(&json);
        assert!(problem.is_none());
    }
}
