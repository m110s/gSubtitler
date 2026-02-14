mod imp;

use adw::prelude::*;
use gtk4::prelude::*;
use gtk4::{gio, glib, FileChooserAction, FileChooserDialog, ResponseType};
use std::path::PathBuf;

use crate::video_player::VideoPlayer;

glib::wrapper! {
    pub struct GSubtitlerWindow(ObjectSubclass<imp::GSubtitlerWindow>)
        @extends adw::ApplicationWindow, gtk4::ApplicationWindow, gtk4::Window, gtk4::Widget,
        @implements gio::ActionGroup, gio::ActionMap, gtk4::Accessible, gtk4::Buildable,
                    gtk4::ConstraintTarget, gtk4::Native, gtk4::Root, gtk4::ShortcutManager;
}

impl GSubtitlerWindow {
    pub fn new(app: &adw::Application) -> Self {
        glib::Object::builder().property("application", app).build()
    }

    pub fn setup_actions(&self) {
        // Open action
        let open_action = gio::SimpleAction::new("open", None);
        open_action.connect_activate(glib::clone!(@weak self as window => move |_, _| {
            window.open_video_file();
        }));
        self.add_action(&open_action);

        // Play/Pause action
        let play_action = gio::SimpleAction::new("play-pause", None);
        play_action.connect_activate(glib::clone!(@weak self as window => move |_, _| {
            window.toggle_playback();
        }));
        self.add_action(&play_action);
    }

    fn open_video_file(&self) {
        let dialog = FileChooserDialog::new(
            Some("Open Video"),
            Some(self),
            FileChooserAction::Open,
            &[
                ("_Cancel", ResponseType::Cancel),
                ("_Open", ResponseType::Accept),
            ],
        );

        // Add video file filters
        let video_filter = gtk4::FileFilter::new();
        video_filter.set_name(Some("Video Files"));
        video_filter.add_mime_type("video/*");
        video_filter.add_pattern("*.mp4");
        video_filter.add_pattern("*.mkv");
        video_filter.add_pattern("*.avi");
        video_filter.add_pattern("*.mov");
        video_filter.add_pattern("*.webm");
        dialog.add_filter(&video_filter);

        let all_filter = gtk4::FileFilter::new();
        all_filter.set_name(Some("All Files"));
        all_filter.add_pattern("*");
        dialog.add_filter(&all_filter);

        dialog.connect_response(
            glib::clone!(@weak self as window => move |dialog, response| {
                if response == ResponseType::Accept {
                    if let Some(file) = dialog.file() {
                        if let Some(path) = file.path() {
                            window.load_video(&path);
                        }
                    }
                }
                dialog.close();
            }),
        );

        dialog.present();
    }

    fn load_video(&self, path: &PathBuf) {
        let imp = self.imp();

        // Update video player
        if let Some(ref player) = *imp.video_player.borrow() {
            player.load_file(path);
        }

        // Update window title
        if let Some(filename) = path.file_name() {
            if let Some(name) = filename.to_str() {
                self.set_title(Some(&format!("{} - gSubtitler", name)));
            }
        }

        // TODO: Search for subtitles automatically
    }

    fn toggle_playback(&self) {
        let imp = self.imp();

        if let Some(ref player) = *imp.video_player.borrow() {
            player.toggle_playback();

            // Update button icon
            let is_playing = player.is_playing();
            let icon_name = if is_playing {
                "media-playback-pause-symbolic"
            } else {
                "media-playback-start-symbolic"
            };
            imp.play_pause_button.set_icon_name(icon_name);
        }
    }

    pub fn update_time_display(&self, position: u64, duration: u64) {
        let imp = self.imp();

        imp.current_time_label.set_text(&format_duration(position));
        imp.duration_label.set_text(&format_duration(duration));

        // Update position scale
        if duration > 0 {
            let fraction = position as f64 / duration as f64;
            imp.position_scale.set_value(fraction);
        }
    }
}

fn format_duration(nanoseconds: u64) -> String {
    let seconds = nanoseconds / 1_000_000_000;
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let secs = seconds % 60;
    let millis = (nanoseconds % 1_000_000_000) / 1_000_000;

    format!("{:02}:{:02}:{:02}.{:03}", hours, minutes, secs, millis)
}
