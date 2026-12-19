//! GTK-side helpers for things the core crate keeps UI-free.

use crate::settings::{AppSettings, ColorScheme};

/// Applies the color scheme from settings to libadwaita
pub fn apply_color_scheme(settings: &AppSettings) {
    let style_manager = adw::StyleManager::default();
    match settings.color_scheme {
        ColorScheme::Light => style_manager.set_color_scheme(adw::ColorScheme::ForceLight),
        ColorScheme::Auto => style_manager.set_color_scheme(adw::ColorScheme::Default),
        ColorScheme::Dark => style_manager.set_color_scheme(adw::ColorScheme::ForceDark),
    }
}

fn is_dark() -> bool {
    adw::StyleManager::default().is_dark()
}

/// Pango markup with the OpenSubtitles language code colored. Theme-aware.
pub fn opensub_lang_markup(lang_iso: &str) -> String {
    // Uppercase first — otherwise "&amp;" would become the invalid entity "&AMP;"
    let escaped = glib::markup_escape_text(&lang_iso.to_uppercase()).to_string();
    match crate::opensubtitles::lang_color(lang_iso, is_dark()) {
        Some(c) => format!("<span foreground=\"{}\" weight=\"bold\" size=\"larger\">{}</span>", c, escaped),
        None => escaped,
    }
}

/// Pango markup with the Titlovi language word colored. Theme-aware.
pub fn titlovi_lang_markup(language: &str) -> String {
    crate::titlovi::lang_markup(language, is_dark())
}
