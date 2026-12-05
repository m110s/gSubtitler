#[macro_use]
mod log_window;
mod rename_panel;
mod recent_files;
mod waveform;
mod application;
mod autosync;
mod mpv_engine;
mod preferences;
mod http;
mod opensubtitles;
mod titlovi;
mod settings;
mod utils;
mod window;

use application::GSubtitlerApplication;
use gtk::prelude::*;

fn main() {
    // Force GL renderer (not Vulkan) — required for mpv OpenGL rendering
    std::env::set_var("GSK_RENDERER", "gl");

    gio::resources_register_include!("gsubtitler.gresource")
        .expect("Failed to register resources.");

    let app = GSubtitlerApplication::new();
    app.run();
}
