use adw::prelude::*;
use adw::subclass::prelude::*;
use glib::subclass::prelude::{ObjectImpl, ObjectSubclass};
use gtk::subclass::prelude::{ApplicationImpl, GtkApplicationImpl};
use std::cell::RefCell;

use crate::window::GSubtitlerWindow;

mod imp {
    use super::*;

    #[derive(Debug, Default)]
    pub struct GSubtitlerApplication {
        pub window: RefCell<Option<GSubtitlerWindow>>,
    }

    impl GSubtitlerApplication {
        fn ensure_window(&self) {
            if self.window.borrow().is_some() {
                self.window.borrow().as_ref().unwrap().present();
                return;
            }
            let app = self.obj();
            let app_ref = app.upcast_ref::<adw::Application>();
            let window = GSubtitlerWindow::new(app_ref);
            window.present();
            *self.window.borrow_mut() = Some(window);
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for GSubtitlerApplication {
        const NAME: &'static str = "GSubtitlerApplication";
        type Type = super::GSubtitlerApplication;
        type ParentType = adw::Application;
    }

    impl ObjectImpl for GSubtitlerApplication {
        fn constructed(&self) {
            self.parent_constructed();

            let obj = self.obj();
            obj.setup_gactions();
            obj.setup_accels();
        }
    }

    impl ApplicationImpl for GSubtitlerApplication {
        fn activate(&self) {
            self.ensure_window();
        }

        fn open(&self, files: &[gio::File], _hint: &str) {
            self.ensure_window();
            if let Some(window) = self.window.borrow().as_ref() {
                for file in files {
                    if let Some(path) = file.path() {
                        let ext = path.extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or("")
                            .to_lowercase();
                        if ["srt", "sub", "ass", "ssa", "vtt"].contains(&ext.as_str()) {
                            window.load_subtitle_file(path);
                        } else {
                            window.load_video(&path);
                        }
                        break; // open first file only
                    }
                }
            }
        }

        fn startup(&self) {
            self.parent_startup();

            // Load CSS
            self.obj().load_css();

            // Apply saved color scheme
            crate::settings::SETTINGS.lock().unwrap().apply_color_scheme();

            // Detect CPU thread count
            let detected = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4) as u32;
            crate::settings::DETECTED_THREADS
                .store(detected, std::sync::atomic::Ordering::Relaxed);
            let manual = crate::settings::SETTINGS.lock().unwrap().vad_threads;
            if manual == 0 {
                app_log!("[startup] CPU threads: {} (auto)", detected);
            } else {
                app_log!("[startup] CPU threads: {} (manual, detected: {})", manual, detected);
            }
        }
    }

    impl GtkApplicationImpl for GSubtitlerApplication {}
    impl AdwApplicationImpl for GSubtitlerApplication {}
}

glib::wrapper! {
    pub struct GSubtitlerApplication(ObjectSubclass<imp::GSubtitlerApplication>)
        @extends adw::Application, gtk::Application, gio::Application,
        @implements gio::ActionGroup, gio::ActionMap;
}

impl GSubtitlerApplication {
    pub fn new() -> Self {
        glib::Object::builder()
            .property("application-id", "io.github.m110s.gSubtitler")
            .property("resource-base-path", "/io/github/m110s/gSubtitler")
            .property("flags", gio::ApplicationFlags::HANDLES_OPEN)
            .build()
    }

    fn setup_gactions(&self) {
        let preferences_action = gio::ActionEntry::builder("preferences")
            .activate(move |app: &Self, _, _| {
                app.show_preferences();
            })
            .build();

        let about_action = gio::ActionEntry::builder("about")
            .activate(move |app: &Self, _, _| {
                app.show_about();
            })
            .build();

        let quit_action = gio::ActionEntry::builder("quit")
            .activate(move |app: &Self, _, _| {
                app.quit();
            })
            .build();

        self.add_action_entries([preferences_action, about_action, quit_action]);
    }

    fn setup_accels(&self) {
        self.set_accels_for_action("app.preferences", &["<primary>comma"]);
        self.set_accels_for_action("app.quit", &["<primary>q"]);
        self.set_accels_for_action("win.open", &["<primary>o"]);
    }

    fn load_css(&self) {
        let provider = gtk::CssProvider::new();
        provider.load_from_resource("/io/github/m110s/gSubtitler/style.css");

        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
    }

    fn show_preferences(&self) {
        if let Some(ref window) = *self.imp().window.borrow() {
            let player = window.imp().player.clone();
            crate::preferences::show_preferences(window, player);
        }
    }

    fn show_about(&self) {
        if let Some(ref window) = *self.imp().window.borrow() {
            let about = adw::AboutDialog::builder()
                .application_name("gSubtitler")
                .application_icon("io.github.m110s.gSubtitler")
                .version(env!("CARGO_PKG_VERSION"))
                .copyright("© 2025–2026")
                .developers(vec!["Milos".to_string(), "Claude.ai".to_string()])
                .website("https://github.com/m110s/gSubtitler")
                .issue_url("https://github.com/m110s/gSubtitler/issues")
                .license_type(gtk::License::Gpl30)
                .comments("Subtitle editor with automatic sync, quality checks and subtitle search")
                .build();
            about.present(Some(window));
        }
    }
}
