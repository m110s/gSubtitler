mod application;
mod preferences;
mod utils;
mod video_player;
mod window;

use application::GSubtitlerApplication;
use gtk4::prelude::*;

fn main() {
    // Initialize GStreamer
    gstreamer::init().expect("Failed to initialize GStreamer");

    // Create and run the application
    let app = GSubtitlerApplication::new();
    app.run();
}
