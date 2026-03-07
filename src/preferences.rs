use adw::prelude::*;
use adw::subclass::prelude::*;
use glib::subclass::prelude::{ObjectImpl, ObjectSubclass};
use gtk::subclass::prelude::{WidgetImpl, WindowImpl};
mod imp {
    use super::*;

    #[derive(Debug, Default)]
    pub struct GSubtitlerPreferences {}

    #[glib::object_subclass]
    impl ObjectSubclass for GSubtitlerPreferences {
        const NAME: &'static str = "GSubtitlerPreferences";
        type Type = super::GSubtitlerPreferences;
        type ParentType = adw::PreferencesWindow;
    }

    impl ObjectImpl for GSubtitlerPreferences {
        fn constructed(&self) {
            self.parent_constructed();
            self.setup_ui();
        }
    }

    impl WidgetImpl for GSubtitlerPreferences {}
    impl WindowImpl for GSubtitlerPreferences {}
    impl AdwWindowImpl for GSubtitlerPreferences {}
    impl PreferencesWindowImpl for GSubtitlerPreferences {}

    impl GSubtitlerPreferences {
        fn setup_ui(&self) {
            let obj = self.obj();

            // General Page
            let general_page = adw::PreferencesPage::builder()
                .name("general")
                .title("General")
                .icon_name("applications-system-symbolic")
                .build();

            // Appearance Group
            let appearance_group = adw::PreferencesGroup::builder().title("Appearance").build();

            let theme_model = gtk::StringList::new(&["System", "Light", "Dark"]);
            let theme_row = adw::ComboRow::builder()
                .title("Theme")
                .subtitle("Select the application theme")
                .model(&theme_model)
                .build();

            theme_row.connect_selected_notify(|row| {
                let style_manager = adw::StyleManager::default();
                match row.selected() {
                    0 => style_manager.set_color_scheme(adw::ColorScheme::Default),
                    1 => style_manager.set_color_scheme(adw::ColorScheme::ForceLight),
                    2 => style_manager.set_color_scheme(adw::ColorScheme::ForceDark),
                    _ => {}
                }
            });

            appearance_group.add(&theme_row);
            general_page.add(&appearance_group);

            // Default Directories Group
            let dirs_group = adw::PreferencesGroup::builder()
                .title("Default Directories")
                .build();

            let folder_row = adw::ActionRow::builder()
                .title("Default Folder")
                .subtitle("Folder to open by default")
                .activatable(true)
                .build();

            let folder_icon = gtk::Image::from_icon_name("folder-open-symbolic");
            folder_row.add_suffix(&folder_icon);

            folder_row.connect_activated(|_row| {
                println!("Default folder clicked");
            });

            dirs_group.add(&folder_row);
            general_page.add(&dirs_group);

            obj.add(&general_page);

            // Video Page
            let video_page = adw::PreferencesPage::builder()
                .name("video")
                .title("Video")
                .icon_name("video-display-symbolic")
                .build();

            let playback_group = adw::PreferencesGroup::builder().title("Playback").build();

            let hw_row = adw::SwitchRow::builder()
                .title("Hardware Acceleration")
                .subtitle("Use GPU for video decoding (requires restart)")
                .active(true)
                .build();

            playback_group.add(&hw_row);

            let volume_adj = gtk::Adjustment::new(100.0, 0.0, 100.0, 5.0, 10.0, 0.0);
            let volume_row = adw::SpinRow::builder()
                .title("Default Volume")
                .subtitle("Volume level when opening videos")
                .adjustment(&volume_adj)
                .digits(0)
                .build();

            playback_group.add(&volume_row);
            video_page.add(&playback_group);
            obj.add(&video_page);

            // Subtitle Page
            let subtitle_page = adw::PreferencesPage::builder()
                .name("subtitle")
                .title("Subtitle")
                .icon_name("text-x-generic-symbolic")
                .build();

            let display_group = adw::PreferencesGroup::builder().title("Display").build();

            let font_row = adw::EntryRow::builder()
                .title("Default Font")
                .text("Sans")
                .build();

            display_group.add(&font_row);

            let size_adj = gtk::Adjustment::new(16.0, 8.0, 72.0, 1.0, 4.0, 0.0);
            let size_row = adw::SpinRow::builder()
                .title("Font Size")
                .adjustment(&size_adj)
                .digits(0)
                .build();

            display_group.add(&size_row);
            subtitle_page.add(&display_group);

            let encoding_group = adw::PreferencesGroup::builder().title("Encoding").build();

            let encoding_model = gtk::StringList::new(&[
                "UTF-8",
                "Windows-1250 (Central European)",
                "Windows-1251 (Cyrillic)",
                "ISO-8859-1",
                "ISO-8859-2",
            ]);
            let encoding_row = adw::ComboRow::builder()
                .title("Default Encoding")
                .subtitle("Character encoding for subtitle files")
                .model(&encoding_model)
                .build();

            encoding_group.add(&encoding_row);

            let auto_detect_row = adw::SwitchRow::builder()
                .title("Auto-detect Encoding")
                .subtitle("Try to detect encoding automatically")
                .active(true)
                .build();

            encoding_group.add(&auto_detect_row);
            subtitle_page.add(&encoding_group);

            let download_group = adw::PreferencesGroup::builder().title("Download").build();

            let auto_load_row = adw::SwitchRow::builder()
                .title("Auto-load Subtitles")
                .subtitle("Automatically search and load subtitles when opening video")
                .active(false)
                .build();

            download_group.add(&auto_load_row);

            let lang_model = gtk::StringList::new(&["Serbian", "English", "Croatian", "Bosnian"]);
            let lang_row = adw::ComboRow::builder()
                .title("Preferred Language")
                .subtitle("Preferred language for downloaded subtitles")
                .model(&lang_model)
                .build();

            download_group.add(&lang_row);
            subtitle_page.add(&download_group);
            obj.add(&subtitle_page);
        }
    }
}

glib::wrapper! {
    pub struct GSubtitlerPreferences(ObjectSubclass<imp::GSubtitlerPreferences>)
        @extends adw::PreferencesWindow, adw::Window, gtk::Window, gtk::Widget,
        @implements gio::ActionGroup, gio::ActionMap, gtk::Accessible, gtk::Buildable,
                    gtk::ConstraintTarget, gtk::Native, gtk::Root, gtk::ShortcutManager;
}

impl GSubtitlerPreferences {
    pub fn new(parent: &impl IsA<gtk::Window>) -> Self {
        glib::Object::builder()
            .property("transient-for", parent)
            .property("default-width", 600)
            .property("default-height", 500)
            .property("modal", true)
            .property("destroy-with-parent", true)
            .property("search-enabled", true)
            .build()
    }
}
