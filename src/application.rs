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
        /// Files for the new process after "Restart Now"
        pub restart: RefCell<Option<Vec<std::path::PathBuf>>>,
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
                            window.open_video(path);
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
            crate::ui_helpers::apply_color_scheme(&crate::settings::SETTINGS.lock().unwrap());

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

    /// Called once the main loop ended: the same process becomes a new gSubtitler.
    pub fn start_again_if_asked(&self) {
        use std::os::unix::process::CommandExt;
        let Some(files) = self.imp().restart.take() else { return };
        let Ok(exe) = std::env::current_exe() else { return };
        // Installed over while running: Linux adds " (deleted)" to the old path
        let exe = exe.to_string_lossy().trim_end_matches(" (deleted)").to_string();
        let error = std::process::Command::new(exe).args(files).exec();
        eprintln!("Restart failed: {error}");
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
                let Some(window) = app.imp().window.borrow().clone() else { return app.quit() };
                let app = app.clone();
                window.after_unsaved_changes(move |win| {
                    win.clean_up();
                    app.quit();
                });
            })
            .build();

        // Preferences › Window layout › Restart Now
        let restart_action = gio::ActionEntry::builder("restart")
            .activate(move |app: &Self, _, _| {
                let Some(window) = app.imp().window.borrow().clone() else { return };
                let app = app.clone();
                window.after_unsaved_changes(move |win| {
                    app.imp().restart.replace(Some(win.open_file().into_iter().collect()));
                    win.clean_up();
                    app.quit();
                });
            })
            .build();

        let shortcuts_action = gio::ActionEntry::builder("shortcuts")
            .activate(move |app: &Self, _, _| {
                app.show_shortcuts();
            })
            .build();

        self.add_action_entries([preferences_action, about_action, quit_action, restart_action, shortcuts_action]);
    }

    fn setup_accels(&self) {
        // Spisak u show_shortcuts() mora da prati ove prečice
        self.set_accels_for_action("app.preferences", &["<primary>comma"]);
        self.set_accels_for_action("app.quit", &["<primary>q"]);
        self.set_accels_for_action("app.shortcuts", &["<primary>question"]);
        self.set_accels_for_action("win.open-video", &["<primary>o"]);
        self.set_accels_for_action("win.open-subtitle", &["<primary><shift>o"]);
        self.set_accels_for_action("win.save", &["<primary>s"]);
        self.set_accels_for_action("win.save-as", &["<primary><shift>s"]);
        self.set_accels_for_action("win.find-subtitles", &["<primary>f"]);
        self.set_accels_for_action("win.close-video", &["<primary>w"]);
        self.set_accels_for_action("win.rename-subtitles", &["<primary><shift>r"]);
        self.set_accels_for_action("win.toggle-logs", &["<primary>l"]);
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

    /// Prozor "Keyboard Shortcuts" (Ctrl+?) — AdwShortcutsDialog (libadwaita 1.8)
    fn show_shortcuts(&self) {
        let Some(ref window) = *self.imp().window.borrow() else { return };
        let dialog = adw::ShortcutsDialog::new();

        let section = |title: &str, items: &[(&str, &str)]| {
            let section = adw::ShortcutsSection::new(Some(title));
            for (name, accel) in items {
                section.add(adw::ShortcutsItem::new(name, accel));
            }
            section
        };

        dialog.add(section("Files", &[
            ("Open Video", "<Control>o"),
            ("Open Subtitle", "<Shift><Control>o"),
            ("Save Subtitle", "<Control>s"),
            ("Save Subtitle As", "<Shift><Control>s"),
            ("Close Video", "<Control>w"),
        ]));
        // Tasteri plejera se obrađuju u window/imp.rs (EventControllerKey, capture faza)
        dialog.add(section("Player", &[
            ("Play / Pause", "space"),
            ("Back / Forward 1 s", "Left Right"),
            ("Back / Forward 5 s", "<Shift>Left <Shift>Right"),
            ("Back / Forward 100 ms", "<Control>Left <Control>Right"),
            ("Audio Track", "a"),
            ("Subtitle Track", "s"),
            ("Video Stats", "<Shift>i"),
            (if window.has_large_video() { "Enlarge Video" } else { "Toggle Sidebar" }, "F9"),
        ]));
        let find = [("Find Subtitles", "<Control>f")];
        dialog.add(section("Tools", &[
            if window.has_large_video() { &find[..] } else { &[] },
            &[("Rename Subtitle Files", "<Shift><Control>r"),
            ("Logs", "<Control>l")],
        ].concat()));
        // Undo / Redo as well (an accel would take Ctrl+Z from the text fields)
        dialog.add(section("Subtitle List", &[
            ("Undo", "<Control>z"),
            ("Redo", "<Shift><Control>z <Control>y"),
            ("Edit Subtitle", "F2"),
            ("Delete Subtitle", "Delete"),
        ]));
        dialog.add(section("General", &[
            ("Main Menu", "F10"),
            ("Preferences", "<Control>comma"),
            ("Keyboard Shortcuts", "<Control>question"),
            ("Quit", "<Control>q"),
        ]));

        dialog.present(Some(window));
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
