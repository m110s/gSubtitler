//! Undo / redo of the subtitle lines (`gsubtitler_core::history`).
//!
//! Every change ends with `mark_subtitle_modified(label)`, which records the step;
//! undo and redo put a whole line list back and refresh only the rows that differ.

use adw::prelude::*;
use glib::subclass::prelude::ObjectSubclassIsExt;
use gtk::{gio, glib};

use super::GSubtitlerWindow;

impl GSubtitlerWindow {
    /// `win.undo` / `win.redo`. The keys (Ctrl+Z, Ctrl+Shift+Z, Ctrl+Y) are handled in
    /// imp.rs, not as accels: an accel would take Ctrl+Z from the text fields.
    pub(super) fn setup_undo_actions(&self) {
        for (name, redo) in [("undo", false), ("redo", true)] {
            let action = gio::SimpleAction::new(name, None);
            action.set_enabled(false);
            let weak = self.downgrade();
            action.connect_activate(move |_, _| {
                if let Some(win) = weak.upgrade() {
                    win.step_history(redo);
                }
            });
            self.add_action(&action);
        }
        self.update_undo_ui();
    }

    /// A subtitle was loaded or closed: its history starts over.
    pub(super) fn reset_history(&self) {
        let imp = self.imp();
        imp.history.borrow_mut().reset(&imp.subtitle_entries.borrow());
        self.dismiss_undo_toast();
        self.update_undo_ui();
        self.update_line_fit();
        self.reset_manual_sync();
        self.reset_auto_sync();
        self.update_check_spots();
        self.update_shift_ui();
    }

    /// The lines were changed by `label` ("Auto Sync", "Edit Line"…): adds the undo
    /// step and refreshes everything that depends on whether the subtitle is modified.
    pub(super) fn mark_subtitle_modified(&self, label: &str) {
        let imp = self.imp();
        imp.history
            .borrow_mut()
            .record(label, &imp.subtitle_entries.borrow(), imp.char_fix_applied.get());
        self.after_lines_changed(label != super::auto_sync::LABEL);
    }

    /// `edit`: not by undo or auto sync, which put whole lists in place.
    fn after_lines_changed(&self, edit: bool) {
        let imp = self.imp();
        self.manual_sync_lines_changed(edit);
        let modified = imp.history.borrow().is_modified();
        imp.subtitle_modified.set(modified);
        if let Some(ref btn) = *imp.save_subtitle_btn.borrow() {
            btn.set_sensitive(modified);
        }
        self.dismiss_undo_toast();
        self.update_undo_ui();
        self.update_line_fit();
        self.auto_sync_lines_changed();
        self.update_check_spots();
        self.update_shift_ui();
    }

    /// After another change its button would undo that one, not the one it talks about.
    fn dismiss_undo_toast(&self) {
        if let Some(toast) = self.imp().undo_toast.take() {
            toast.dismiss();
        }
    }

    fn step_history(&self, redo: bool) {
        let imp = self.imp();
        let restored = {
            let mut history = imp.history.borrow_mut();
            if redo { history.redo() } else { history.undo() }
        };
        let Some(r) = restored else { return };
        app_log!("[{}] {}", if redo { "redo" } else { "undo" }, r.label);

        let old = imp.subtitle_entries.replace(r.entries.to_vec());
        imp.char_fix_applied.set(r.char_fix_applied);
        if old.len() == r.entries.len() {
            for (i, (a, b)) in old.iter().zip(r.entries.iter()).enumerate() {
                if a != b {
                    self.refresh_subtitle_row(i);
                }
            }
        } else {
            let selected = imp.waveform_selected_idx.get();
            self.rebuild_subtitle_list();
            self.select_subtitle_row(selected.clamp(0, r.entries.len().max(1) as i32 - 1));
        }
        self.write_temp_and_reload_mpv();
        self.after_lines_changed(false);
        self.run_qc_checks();
        self.show_toast(&format!("{}: {}", if redo { "Done again" } else { "Undone" }, r.label));
    }

    /// Select a row of the list; one that was out of sight comes to the middle.
    pub(super) fn select_subtitle_row(&self, idx: i32) {
        let list = self.imp().subtitle_list_box.borrow().clone();
        if let Some((list, row)) = list.and_then(|l| l.row_at_index(idx).map(|r| (l, r))) {
            // Before the focus, which scrolls only until the row touches the edge
            let in_sight = self.subtitle_row_in_sight(&row);
            list.select_row(Some(&row));
            row.grab_focus();
            if !in_sight {
                self.scroll_to_selected();
            }
        }
    }

    /// Select a row the user is taken to (a check, the next mismatch): always in the middle,
    /// with the lines before and after it.
    pub(super) fn go_to_subtitle_row(&self, idx: i32) {
        self.select_subtitle_row(idx);
        self.scroll_to_selected();
    }

    /// Top and height of a row, counted from the start of the list: its place on the screen
    /// is one frame late after a scroll.
    fn subtitle_row_place(row: &gtk::ListBoxRow) -> Option<(f64, f64)> {
        let b = row.compute_bounds(&row.parent()?.parent()?)?;
        Some((f64::from(b.y()), f64::from(b.height())))
    }

    fn subtitle_row_in_sight(&self, row: &gtk::ListBoxRow) -> bool {
        let Some(adj) = self.imp().subtitle_scrolled.borrow().as_ref().map(|s| s.vadjustment()) else { return false };
        Self::subtitle_row_place(row).is_some_and(|(top, height)| {
            height > 0.0 && top >= adj.value() && top + height <= adj.value() + adj.page_size()
        })
    }

    /// Puts the selected line in the middle once the list has its new layout.
    pub(super) fn scroll_to_selected(&self) {
        /// The layout of a frame comes after its ticks, and a list with other widths can
        /// need a few frames until every row has its height.
        const FRAMES: std::ops::RangeInclusive<u32> = 3..=10;
        let Some(list) = self.imp().subtitle_list_box.borrow().clone() else { return };
        let weak = self.downgrade();
        let frame = std::cell::Cell::new(0);
        list.add_tick_callback(move |list, _| {
            frame.set(frame.get() + 1);
            if frame.get() >= *FRAMES.start() {
                let scrolled = weak.upgrade().and_then(|w| w.imp().subtitle_scrolled.borrow().clone());
                // Not a row the QC filter hides
                let row = list.selected_row().filter(|r| r.is_child_visible());
                if let (Some(scrolled), Some((top, height))) = (scrolled, row.and_then(|r| Self::subtitle_row_place(&r))) {
                    let adj = scrolled.vadjustment();
                    adj.set_value(top + height / 2.0 - adj.page_size() / 2.0);
                }
            }
            if frame.get() < *FRAMES.end() { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
        });
    }

    fn update_undo_ui(&self) {
        let imp = self.imp();
        let history = imp.history.borrow();
        for (name, verb, keys, label, btn) in [
            ("undo", "Undo", "Ctrl+Z", history.undo_label(), &imp.undo_button),
            ("redo", "Redo", "Ctrl+Shift+Z", history.redo_label(), &imp.redo_button),
        ] {
            if let Some(action) = self.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                action.set_enabled(label.is_some());
            }
            if let Some(ref btn) = *btn.borrow() {
                btn.set_tooltip_text(Some(&match label {
                    Some(l) => format!("{verb}: {l} ({keys})"),
                    None => format!("{verb} ({keys})"),
                }));
            }
        }
    }

    /// Toast for a change that is easy to take back.
    pub(super) fn show_undo_toast(&self, message: &str) {
        if let Some(ref overlay) = *self.imp().toast_overlay.borrow() {
            let toast = adw::Toast::builder()
                .title(message)
                .timeout(6)
                .button_label("Undo")
                .action_name("win.undo")
                .build();
            overlay.dismiss_all();
            overlay.add_toast(toast.clone());
            self.imp().undo_toast.replace(Some(toast));
        }
    }
}
