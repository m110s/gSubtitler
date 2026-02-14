use adw::subclass::prelude::*;
use glib::subclass::prelude::{ObjectImpl, ObjectSubclass};
use gtk4::prelude::*;
use gtk4::subclass::prelude::{
    AdwApplicationWindowImpl, ApplicationWindowImpl, TemplateChild, WidgetImpl, WindowImpl,
};
use std::cell::RefCell;

use crate::video_player::VideoPlayer;

pub struct GSubtitlerWindow {
    pub split_view: TemplateChild<adw::NavigationSplitView>,
    pub open_button: TemplateChild<gtk4::Button>,
    pub menu_button: TemplateChild<gtk4::MenuButton>,
    pub video_picture: TemplateChild<gtk4::Picture>,
    pub play_pause_button: TemplateChild<gtk4::Button>,
    pub position_scale: TemplateChild<gtk4::Scale>,
    pub current_time_label: TemplateChild<gtk4::Label>,
    pub duration_label: TemplateChild<gtk4::Label>,
    pub subtitle_list: TemplateChild<gtk4::ListBox>,
    pub recent_files_list: TemplateChild<gtk4::ListBox>,
    pub video_player: RefCell<Option<VideoPlayer>>,
}

#[glib::object_subclass]
impl ObjectSubclass for GSubtitlerWindow {
    const NAME: &'static str = "GSubtitlerWindow";
    type Type = super::GSubtitlerWindow;
    type ParentType = adw::ApplicationWindow;

    fn class_init(klass: &mut Self::Class) {
        klass.bind_template();
    }

    fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
        obj.init_template();
    }
}

impl ObjectImpl for GSubtitlerWindow {
    fn constructed(&self) {
        self.parent_constructed();

        let obj = self.obj();

        // Setup actions
        obj.setup_actions();

        // Setup menu
        self.setup_menu();

        // Setup button handlers
        self.setup_button_handlers(obj.clone());

        // Initialize video player
        self.init_video_player();

        // Setup subtitle list
        self.setup_subtitle_list();
    }
}

impl GSubtitlerWindow {
    fn setup_menu(&self) {
        let menu = gtk4::Builder::from_resource("/com/gsubtitler/GSubtitler/ui/window.ui")
            .object::<gio::MenuModel>("primary_menu")
            .expect("Failed to get menu model");

        self.menu_button.set_menu_model(Some(&menu));
    }

    fn setup_button_handlers(&self, obj: super::GSubtitlerWindow) {
        // Open button
        self.open_button
            .connect_clicked(glib::clone!(@weak obj => move |_| {
                obj.open_video_file();
            }));

        // Play/Pause button
        self.play_pause_button
            .connect_clicked(glib::clone!(@weak obj => move |_| {
                obj.toggle_playback();
            }));
    }

    fn init_video_player(&self) {
        // For now, just leave the video picture empty
        // In a full implementation, we would set up GStreamer here
        self.video_picture
            .set_paintable(None::<&gtk4::gdk::Paintable>);
    }

    fn setup_subtitle_list(&self) {
        // Add placeholder subtitle entries
        for i in 1..=5 {
            let row = gtk4::ListBoxRow::new();
            let box_container = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
            box_container.set_margin_top(8);
            box_container.set_margin_bottom(8);
            box_container.set_margin_start(12);
            box_container.set_margin_end(12);

            let time_label = gtk4::Label::new(Some(&format!(
                "00:00:{:02}.000 --> 00:00:{:02}.000",
                i * 2,
                i * 2 + 2
            )));
            time_label.add_css_class("monospace");
            time_label.set_xalign(0.0);

            let text_label = gtk4::Label::new(Some(&format!("Subtitle text line {}", i)));
            text_label.set_xalign(0.0);
            text_label.set_wrap(true);
            text_label.set_wrap_mode(gtk4::pango::WrapMode::WordChar);

            box_container.append(&time_label);
            box_container.append(&text_label);

            row.set_child(Some(&box_container));
            self.subtitle_list.append(&row);
        }
    }
}

impl WidgetImpl for GSubtitlerWindow {}
impl WindowImpl for GSubtitlerWindow {}
impl ApplicationWindowImpl for GSubtitlerWindow {}
impl AdwApplicationWindowImpl for GSubtitlerWindow {}
