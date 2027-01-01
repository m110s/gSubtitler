//! Opening files, unsaved changes and renamed subtitles.
//!
//! Everything the USER opens goes through `open_video` / `open_subtitle`, which ask
//! about unsaved changes first; `load_video` / `load_subtitle` replace what is open
//! without asking.

use adw::prelude::*;
use glib::subclass::prelude::ObjectSubclassIsExt;
use gtk::glib;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::GSubtitlerWindow;

impl GSubtitlerWindow {
    /// A subtitle without a video keeps its place, whatever the name of the video is.
    pub fn open_video(&self, path: PathBuf) {
        if self.imp().subtitle_path.borrow().is_some() && self.imp().current_video_path_thumb.borrow().is_none() {
            self.leave_large_video();
            self.load_alone(|win| win.load_video(&path));
        } else {
            self.after_unsaved_changes(move |win| {
                win.leave_large_video();
                win.load_video(&path);
            });
        }
    }

    /// A video without a subtitle stays, also when the subtitle has a video of its own.
    pub fn open_subtitle(&self, path: PathBuf) {
        if self.imp().subtitle_path.borrow().is_none() && self.imp().current_video_path_thumb.borrow().is_some() {
            self.leave_large_video();
            self.load_alone(|win| win.load_subtitle(&path));
        } else {
            self.after_unsaved_changes(move |win| {
                win.leave_large_video();
                win.load_subtitle(&path);
            });
        }
    }

    /// Both are new, whatever their names are.
    pub(super) fn open_pair(&self, video: PathBuf, subtitle: PathBuf) {
        self.after_unsaved_changes(move |win| {
            win.leave_large_video();
            win.load_alone(|win| win.load_subtitle(&subtitle));
            if *win.imp().subtitle_path.borrow() == Some(subtitle) {
                win.load_alone(|win| win.load_video(&video));
            } else {
                // It cannot be read, the message is on the screen
                win.load_video(&video);
            }
        });
    }

    /// Loads one file and leaves the other one as it is: no search for a file with the
    /// same name, and the open lines stay.
    fn load_alone(&self, load: impl FnOnce(&Self)) {
        self.imp().auto_loading.set(true);
        load(self);
        self.imp().auto_loading.set(false);
    }

    /// Runs `then` at once, or after the user saved or gave up the changes.
    pub(crate) fn after_unsaved_changes(&self, then: impl FnOnce(&Self) + 'static) {
        self.ask_about_changes(false, self.upcast_ref(), move |win, go_on| {
            if go_on {
                then(win);
            }
        });
    }

    /// Asks over `parent` when there are unsaved changes; `then` gets false for Cancel.
    /// `replaced`: the open file itself is about to be replaced, so saving would not help.
    pub(super) fn ask_about_changes(
        &self,
        replaced: bool,
        parent: &gtk::Widget,
        then: impl FnOnce(&Self, bool) + 'static,
    ) {
        let imp = self.imp();
        if !imp.subtitle_modified.get() {
            then(self, true);
            return;
        }
        // One question at a time (Ctrl+Q twice, a file dropped while it is open)
        if imp.asking_about_changes.replace(true) {
            then(self, false);
            return;
        }
        let name = imp
            .subtitle_path
            .borrow()
            .as_deref()
            .and_then(Path::file_name)
            .map_or_else(|| "The subtitle".into(), |n| format!("“{}”", n.to_string_lossy()));
        let (heading, body, discard) = if replaced {
            ("Replace the Open Subtitle?", "The download replaces the file, and they will be lost.", "Replace")
        } else {
            ("Save Changes?", "They will be lost if you don’t save them.", "Discard")
        };
        let body = format!("{name} has changes that are not saved. {body}");
        let dialog = adw::AlertDialog::new(Some(heading), Some(&body));
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("discard", discard);
        dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
        if !replaced {
            dialog.add_response("save", "Save");
            dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
            dialog.set_default_response(Some("save"));
        }
        dialog.set_close_response("cancel");
        let weak = self.downgrade();
        let then = Cell::new(Some(then));
        dialog.connect_response(None, move |_, response| {
            let Some(win) = weak.upgrade() else { return };
            win.imp().asking_about_changes.set(false);
            let Some(then) = then.take() else { return };
            match response {
                "discard" => then(&win, true),
                "save" => win.save_subtitle_then(then),
                _ => then(&win, false),
            }
        });
        dialog.present(Some(parent));
    }

    /// What to open again after a restart.
    pub(crate) fn files_to_reopen(&self) -> Vec<PathBuf> {
        let video = self.imp().current_video_path_thumb.borrow().clone().map(PathBuf::from);
        video.into_iter().chain(self.imp().subtitle_path.borrow().clone()).collect()
    }

    /// Before the app quits: what a normal close of the window does.
    pub(crate) fn clean_up(&self) {
        self.cleanup_temp_subtitle();
        crate::waveform::kill_running_extraction();
        Self::cleanup_waveform_wav();
        if let Ok(mut s) = crate::settings::SETTINGS.lock() {
            s.window_width = self.width();
            s.window_height = self.height();
            s.save();
        }
    }

    /// The Rename panel renamed files (`from`, `to`). The video, its analysis and the
    /// open lines with their changes and undo steps stay: only the name follows. A
    /// subtitle that now belongs to the open video is loaded when nothing would be lost.
    pub(super) fn on_subtitles_renamed(&self, renamed: &[(PathBuf, PathBuf)]) {
        let imp = self.imp();
        let open = imp.subtitle_path.borrow().clone();
        if let Some((from, to)) = renamed.iter().find(|(from, _)| Some(from) == open.as_ref()) {
            app_log!("[rename] the open subtitle is now {}", to.display());
            // The temporary file for mpv has the old name
            self.cleanup_temp_subtitle();
            imp.subtitle_path.replace(Some(to.clone()));
            self.show_subtitle_name(to);
            if imp.subtitle_modified.get() {
                self.write_temp_and_reload_mpv();
            } else if imp.video_file_loaded.get() {
                self.add_subtitle_to_mpv(to);
            }
            if let (Some(from), Some(to)) = (from.to_str(), to.to_str()) {
                crate::recent_files::remove(from);
                crate::recent_files::add(to);
            }
        }

        let open = imp.subtitle_path.borrow().clone();
        let video = imp.current_video_path_thumb.borrow().clone().map(PathBuf::from);
        match (video, open) {
            (Some(video), open) => {
                let own = gsubtitler_core::subfile::find_matching_subtitle(&video);
                if let Some(own) = own.filter(|own| Some(own) != open.as_ref()) {
                    let new = renamed.iter().any(|(_, to)| *to == own);
                    if new && !imp.subtitle_modified.get() {
                        self.load_subtitle(&own);
                    }
                }
            }
            (None, Some(subtitle)) => {
                if let Some(video) = gsubtitler_core::subfile::find_matching_video(&subtitle) {
                    // "auto loading" = keep the open lines
                    imp.auto_loading.set(true);
                    self.load_video(&video);
                    imp.auto_loading.set(false);
                }
            }
            (None, None) => {}
        }
    }

    /// File name above the list.
    pub(super) fn show_subtitle_name(&self, path: &Path) {
        if let Some(ref label) = *self.imp().subtitle_file_name_label.borrow() {
            let name = path.file_name().map_or_else(|| "Unknown".into(), |n| n.to_string_lossy());
            label.set_label(&name);
            label.set_tooltip_text(Some(&format!("{name}\n\n{}", path.display())));
        }
    }

    /// Save, or Save As when the format cannot be written in place (then nothing goes
    /// on if that is cancelled).
    fn save_subtitle_then(&self, then: impl FnOnce(&Self, bool) + 'static) {
        let path = self.imp().subtitle_path.borrow().clone();
        match path {
            Some(path) if gsubtitler_core::subfile::is_srt(&path) => {
                let saved = self.save_subtitle_to(&path, "srt");
                then(self, saved);
            }
            _ => self.show_save_as_dialog_then(Some(Rc::new(Cell::new(Some(Box::new(|win: &Self| then(win, true)) as super::Then))))),
        }
    }
}
