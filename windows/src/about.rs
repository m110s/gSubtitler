//! Settings › About (Linux: application.rs, AdwAboutDialog): icon, name, version,
//! description, developers, license, website. The Windows installer carries mpv,
//! FFmpeg, 7-Zip and ONNX Runtime with their licenses.

use crate::fluent::{Fluent, glyph, icon};
use crate::settings_ui::{Card, Section, about_card, links};
use gpui_kit::*;
use std::sync::{Arc, OnceLock};

const NAME: &str = "gSubtitler";
const COMMENTS: &str = "Subtitle editor with automatic sync, quality checks and subtitle search";
const DEVELOPERS: &str = "Milos, Claude.ai";
const COPYRIGHT: &str = "© 2025–2026";
const WEBSITE: &[(&str, &str)] =
    &[("github.com/m110s/gSubtitler", "https://github.com/m110s/gSubtitler"), ("Report an issue", "https://github.com/m110s/gSubtitler/issues")];
const LICENSE: &[(&str, &str)] = &[("GNU GPL v3.0", "https://www.gnu.org/licenses/gpl-3.0.html")];
/// Bundled with the Windows version
const MPV: &[(&str, &str)] = &[("mpv.io (GPL v3)", "https://mpv.io")];
const FFMPEG: &[(&str, &str)] = &[("ffmpeg.org (GPL v3)", "https://ffmpeg.org")];
const SEVEN_ZIP: &[(&str, &str)] = &[("7-zip.org (LGPL v2.1, unRAR)", "https://7-zip.org")];
const ONNX: &[(&str, &str)] = &[("onnxruntime.ai (MIT)", "https://onnxruntime.ai")];

fn app_icon() -> Arc<Image> {
    static ICON: OnceLock<Arc<Image>> = OnceLock::new();
    ICON.get_or_init(|| {
        let svg = include_str!("../../resources/icons/scalable/apps/io.github.m110s.gSubtitler.svg");
        Arc::new(Image::from_bytes(ImageFormat::Svg, svg.as_bytes().to_vec()))
    })
    .clone()
}

/// Settings › About
pub fn sections(f: &Fluent) -> Vec<Section> {
    vec![
        Section::new(
            "",
            vec![
                about_card(app_icon(), NAME, env!("CARGO_PKG_VERSION"), COMMENTS, f),
                Card::new(glyph(icon::GLOBE), "Website").about("Source code and new versions").control(links("website", WEBSITE)),
                Card::new(glyph(icon::CONTACT), "Developers").about(DEVELOPERS),
                Card::new(glyph(icon::DOCUMENT), "License").about(COPYRIGHT).control(links("license", LICENSE)),
            ],
        ),
        Section::new(
            "Comes with gSubtitler",
            vec![
                Card::new(glyph(icon::VIDEO), "mpv").about("Plays the video").control(links("mpv", MPV)),
                Card::new(glyph(icon::AUDIO), "FFmpeg").about("Reads the audio for the analysis").control(links("ffmpeg", FFMPEG)),
                Card::new(glyph(icon::ZIP), "7-Zip").about("Opens downloaded archives").control(links("7zip", SEVEN_ZIP)),
                Card::new(glyph(icon::VOLUME), "ONNX Runtime").about("Finds speech in the audio").control(links("onnx", ONNX)),
            ],
        ),
    ]
}
