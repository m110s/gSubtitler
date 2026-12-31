#[macro_use]
mod log_window;
mod rename_panel;
mod application;
mod mpv_engine;
mod preferences;
mod prefs_lists;
mod theme_picker;
mod layout_picker;
mod catalog_combo;
mod window;
mod ui_helpers;

// Logic without UI lives in crates/gsubtitler-core (shared with the Windows version);
// re-exported so `crate::utils::…` etc. keep working
pub use gsubtitler_core::{autosync, catalog, http, opensubtitles, recent_files, settings, titlovi, utils, waveform};

use application::GSubtitlerApplication;
use gtk::prelude::*;

fn main() {
    // Force GL renderer (not Vulkan) — required for mpv OpenGL rendering
    std::env::set_var("GSK_RENDERER", "gl");

    gio::resources_register_include!("gsubtitler.gresource")
        .expect("Failed to register resources.");

    let app = GSubtitlerApplication::new();
    app.run();
    app.start_again_if_asked();
}
