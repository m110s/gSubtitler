use adw::prelude::*;
use adw::subclass::prelude::*;
use glib::subclass::prelude::{ObjectImpl, ObjectSubclass};
use gtk4::prelude::*;
use gtk4::subclass::prelude::{ApplicationImpl, GtkApplicationImpl};
use std::cell::RefCell;

use crate::preferences::GSubtitlerPreferences;
use crate::window::GSubtitlerWindow;

mod imp {
    use super::*;

    #[derive(Debug, Default)]
    pub struct GSubtitlerApplication {
        pub window: RefCell<Option<GSubtitlerWindow>>,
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
            let application = self.obj();

            // Get or create window
            let window = if let Some(ref window) = *self.window.borrow() {
                window.clone()
            } else {
                let window = GSubtitlerWindow::new(&*application);
                self.window.replace(Some(window.clone()));
                window
            };

            window.present();
        }

        fn startup(&self) {
            self.parent_startup();

            // Load CSS
            self.obj().load_css();
        }
    }

    impl GtkApplicationImpl for GSubtitlerApplication {}
    impl AdwApplicationImpl for GSubtitlerApplication {}
}

glib::wrapper! {
    pub struct GSubtitlerApplication(ObjectSubclass<imp::GSubtitlerApplication>)
        @extends adw::Application, gtk4::Application, gio::Application,
        @implements gio::ActionGroup, gio::ActionMap;
}

impl GSubtitlerApplication {
    pub fn new() -> Self {
        glib::Object::builder()
            .property("application-id", "com.gsubtitler.GSubtitler")
            .property("resource-base-path", "/com/gsubtitler/GSubtitler")
            .build()
    }

    fn setup_gactions(&self) {
        // Preferences action
        let preferences_action = gio::ActionEntry::builder("preferences")
            .activate(move |app: &Self, _, _| {
                app.show_preferences();
            })
            .build();

        // About action
        let about_action = gio::ActionEntry::builder("about")
            .activate(move |app: &Self, _, _| {
                app.show_about();
            })
            .build();

        // Quit action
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
        let provider = gtk4::CssProvider::new();
        provider.load_from_resource("/com/gsubtitler/GSubtitler/style.css");

        if let Some(display) = gdk4::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
    }

    fn show_preferences(&self) {
        if let Some(ref window) = *self.imp().window.borrow() {
            let preferences = GSubtitlerPreferences::new(window);
            preferences.present();
        }
    }

    fn show_about(&self) {
        if let Some(ref window) = *self.imp().window.borrow() {
            let about = adw::AboutWindow::builder()
                .transient_for(window)
                .application_name("gSubtitler")
                .application_icon("com.gsubtitler.GSubtitler")
                .developer_name("gSubtitler Team")
                .version("0.1.0")
                .developers(["Developer"])
                .copyright("© 2025 gSubtitler")
                .license_type(gtk4::License::Gpl30)
                .website("https://github.com/gsubtitler")
                .issue_url("https://github.com/gsubtitler/issues")
                .build();

            about.present();
        }
    }
}
