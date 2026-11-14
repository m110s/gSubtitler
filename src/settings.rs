use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub enum ColorScheme {
    Light,
    #[default]
    Auto,
    Dark,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    // General
    pub color_scheme: ColorScheme,
    pub video_area_draggable: bool,
    pub show_subtitle_colors: bool,
    pub stats_font_size: u32,
    pub max_recent_files: u32,
    pub window_width: i32,
    pub window_height: i32,

    // VAD
    pub use_rnnoise: bool,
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

    // OpenSubtitles
    pub opensubtitles_api_key: String,
    pub opensubtitles_languages: String,

    // OpenSubtitles — sorting & filtering
    #[serde(default = "default_true")]
    pub opensub_filter_by_title: bool,
    #[serde(default = "default_true")]
    pub opensub_sort_by_lang: bool,
    #[serde(default = "default_opensub_first_lang")]
    pub opensub_first_language: String, // ISO code: "sr"|"hr"|"bs"|"sl"|"mk"|"en"

    // Titlovi.com
    pub titlovi_username: String,
    pub titlovi_password: String,
    pub titlovi_token: String,
    pub titlovi_token_expires: i64, // Unix timestamp, 0 = no token
    pub titlovi_user_id: i64,
    pub titlovi_languages: String, // pipe-separated: "Srpski|Hrvatski|Engleski"

    // Titlovi.com — sorting (3 ordered priorities, each independently toggleable)
    #[serde(default = "default_true")]
    pub titlovi_sort1_enabled: bool,
    #[serde(default = "default_sort1_mode")]
    pub titlovi_sort1_mode: String, // "season_pack" | "episode"
    #[serde(default = "default_true")]
    pub titlovi_sort2_enabled: bool,
    #[serde(default = "default_sort2_first_lang")]
    pub titlovi_sort2_first_language: String, // "Srpski" | "Cirilica" | "Hrvatski" | "Bosanski" | "Engleski"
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
    pub sub_bold: bool,
    pub sub_italic: bool,
    pub sub_border_style: String,
    pub sub_border_size: f64,
    pub sub_shadow_offset: f64,
    pub sub_margin_y: u32,
}

fn default_true() -> bool { true }
fn default_sort1_mode() -> String { "season_pack".to_string() }
fn default_sort2_first_lang() -> String { "Srpski".to_string() }
fn default_sort3_mode() -> String { "date".to_string() }
fn default_opensub_first_lang() -> String { "sr".to_string() }
fn default_video_timing_offset_ms() -> u32 { 60 }

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            color_scheme: ColorScheme::Auto,
            video_area_draggable: false,
            show_subtitle_colors: true,
            stats_font_size: 20,
            max_recent_files: 10,
            window_width: 1430,
            window_height: 900,
            use_rnnoise: false,
            vad_threads: 0,
            opensubtitles_api_key: String::new(),
            download_ask_overwrite: false,
            opensubtitles_languages: "sr,hr,en".to_string(),
            opensub_filter_by_title: true,
            opensub_sort_by_lang: true,
            opensub_first_language: "sr".to_string(),
            titlovi_username: String::new(),
            titlovi_password: String::new(),
            titlovi_token: String::new(),
            titlovi_token_expires: 0,
            titlovi_user_id: 0,
            titlovi_languages: "Srpski|Cirilica|Hrvatski|Bosanski|Engleski".to_string(),
            titlovi_sort1_enabled: true,
            titlovi_sort1_mode: "season_pack".to_string(),
            titlovi_sort2_enabled: true,
            titlovi_sort2_first_language: "Srpski".to_string(),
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
            save_as_encoding: "Windows-1250".to_string(),
            save_as_line_ending: "CRLF".to_string(),
            sub_font: "Sans".to_string(),
            sub_font_size: 26,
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

    pub fn load() -> Self {
        let path = Self::config_path();
        if path.exists() {
            if let Ok(content) = std::fs::read_to_string(&path) {
                if let Ok(mut settings) = serde_json::from_str::<Self>(&content) {
                    if settings.titlovi_languages == "Srpski|Hrvatski|Engleski" {
                        settings.titlovi_languages =
                            "Srpski|Cirilica|Hrvatski|Bosanski|Engleski".to_string();
                        settings.save();
                    }
                    return settings;
                }
            }
        }
        Self::default()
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

    pub fn apply_color_scheme(&self) {
        let style_manager = adw::StyleManager::default();
        match self.color_scheme {
            ColorScheme::Light => style_manager.set_color_scheme(adw::ColorScheme::ForceLight),
            ColorScheme::Auto => style_manager.set_color_scheme(adw::ColorScheme::Default),
            ColorScheme::Dark => style_manager.set_color_scheme(adw::ColorScheme::ForceDark),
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
