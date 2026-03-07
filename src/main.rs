mod application;
mod preferences;
mod utils;
mod window;

use application::GSubtitlerApplication;
use gtk::prelude::*;

fn main() {
    gio::resources_register_include!("gsubtitler.gresource")
        .expect("Failed to register resources.");

    let app = GSubtitlerApplication::new();
    app.run();
}
