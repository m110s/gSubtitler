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

            // Try to get existing window first
            if let Some(window) = self.window.borrow().as_ref() {
                let window = window.clone();
                window.present();
                return;
            }

            // Create new window
            let app = application.upcast_ref::<adw::Application>();
            let window = GSubtitlerWindow::new(app);
            window.present();
            *self.window.borrow_mut() = Some(window);
        }

        fn startup(&self) {
            self.parent_startup();

            // Load CSS
            self.obj().load_css();

            // Apply saved color scheme
            crate::settings::SETTINGS.lock().unwrap().apply_color_scheme();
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
        let provider = gtk::CssProvider::new();
        provider.load_from_resource("/com/gsubtitler/GSubtitler/style.css");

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
            let about = adw::AboutDialog::new();
            about.set_application_name("gSubtitler");
            about.set_application_icon("com.gsubtitler.GSubtitler");
            about.set_developer_name("gSubtitler Team");
            about.set_version("0.1.0");
            about.set_developers(&["Developer"]);
            about.set_copyright("© 2025 gSubtitler");
            about.set_license_type(gtk::License::Gpl30);
            about.set_website("https://github.com/gsubtitler");
            about.set_issue_url("https://github.com/gsubtitler/issues");
            about.present(Some(window));
        }
    }
}
