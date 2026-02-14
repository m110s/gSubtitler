use adw::prelude::*;
use adw::subclass::prelude::*;
use glib::subclass::prelude::{ObjectImpl, ObjectSubclass};
use gtk4::prelude::*;
use gtk4::subclass::prelude::{WidgetImpl, WindowImpl};
use std::cell::RefCell;

mod imp {
    use super::*;

    pub struct GSubtitlerPreferences {
        pub theme_row: TemplateChild<adw::ComboRow>,
        pub default_folder_row: TemplateChild<adw::ActionRow>,
        pub hw_acceleration_row: TemplateChild<adw::SwitchRow>,
        pub default_volume_row: TemplateChild<adw::SpinRow>,
        pub default_font_row: TemplateChild<adw::EntryRow>,
        pub font_size_row: TemplateChild<adw::SpinRow>,
        pub encoding_row: TemplateChild<adw::ComboRow>,
        pub auto_detect_encoding_row: TemplateChild<adw::SwitchRow>,
        pub auto_load_subtitles_row: TemplateChild<adw::SwitchRow>,
        pub preferred_language_row: TemplateChild<adw::ComboRow>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for GSubtitlerPreferences {
        const NAME: &'static str = "GSubtitlerPreferences";
        type Type = super::GSubtitlerPreferences;
        type ParentType = adw::PreferencesWindow;
    }

    impl ObjectImpl for GSubtitlerPreferences {
        fn constructed(&self) {
            self.parent_constructed();
            self.setup_handlers();
        }
    }

    impl WidgetImpl for GSubtitlerPreferences {}
    impl WindowImpl for GSubtitlerPreferences {}
    impl AdwWindowImpl for GSubtitlerPreferences {}
    impl PreferencesWindowImpl for GSubtitlerPreferences {}

    impl GSubtitlerPreferences {
        fn setup_handlers(&self) {
            // Theme change handler
            self.theme_row.connect_selected_notify(|row| {
                let style_manager = adw::StyleManager::default();
                match row.selected() {
                    0 => style_manager.set_color_scheme(adw::ColorScheme::Default),
                    1 => style_manager.set_color_scheme(adw::ColorScheme::ForceLight),
                    2 => style_manager.set_color_scheme(adw::ColorScheme::ForceDark),
                    _ => {}
                }
            });

            // Default folder handler
            self.default_folder_row.connect_activated(|_row| {
                // TODO: Open folder chooser dialog
                println!("Default folder clicked");
            });
        }
    }
}

glib::wrapper! {
    pub struct GSubtitlerPreferences(ObjectSubclass<imp::GSubtitlerPreferences>)
        @extends adw::PreferencesWindow, adw::Window, gtk4::Window, gtk4::Widget,
        @implements gio::ActionGroup, gio::ActionMap, gtk4::Accessible, gtk4::Buildable,
                    gtk4::ConstraintTarget, gtk4::Native, gtk4::Root, gtk4::ShortcutManager;
}

impl GSubtitlerPreferences {
    pub fn new(parent: &impl IsA<gtk4::Window>) -> Self {
        glib::Object::builder()
            .property("transient-for", parent)
            .build()
    }
}
