//! "Shift all lines": small steps earlier or later, heard and seen at once.

use adw::prelude::*;
use glib::subclass::prelude::ObjectSubclassIsExt;
use gtk::glib;

use super::GSubtitlerWindow;
use crate::utils;
use gsubtitler_core::history::SHIFT_LABEL;

/// Buttons of `window.ui` and what they do (ms).
const STEPS: [(&str, i64); 4] =
    [("shift_back_1s", -1000), ("shift_back_100ms", -100), ("shift_fwd_100ms", 100), ("shift_fwd_1s", 1000)];

impl GSubtitlerWindow {
    pub(super) fn setup_shift(&self, builder: &gtk::Builder) {
        let imp = self.imp();
        imp.shift_row.replace(builder.object("shift_row"));
        for (id, ms) in STEPS {
            let Some(btn) = builder.object::<gtk::Button>(id) else { continue };
            let weak = self.downgrade();
            btn.connect_clicked(move |_| {
                if let Some(win) = weak.upgrade() {
                    win.shift_all_lines(ms);
                }
            });
            imp.shift_buttons.borrow_mut().push(btn);
        }
        self.update_shift_ui();
    }

    pub(super) fn shift_all_lines(&self, ms: i64) {
        let imp = self.imp();
        let moved = utils::shift_all(&mut imp.subtitle_entries.borrow_mut(), ms);
        if moved == 0 {
            return;
        }
        if !imp.manual_sync.borrow().placed().is_empty() {
            imp.manual_sync.borrow_mut().shift(&imp.subtitle_entries.borrow(), moved);
            self.remember_manual_lines();
        }
        self.write_temp_and_reload_mpv();
        // Redraws every row and runs the quality checks
        self.refresh_all_lines();
        self.mark_subtitle_modified(SHIFT_LABEL);
    }

    /// How far the lines are from the file, read from the lines themselves: right after
    /// Undo and Auto Sync too.
    pub(super) fn update_shift_ui(&self) {
        let imp = self.imp();
        let entries = imp.subtitle_entries.borrow();
        // No line can start before 0:00
        let at_start = entries.iter().any(|e| e.start_ms == 0);
        for (btn, (_, ms)) in imp.shift_buttons.borrow().iter().zip(STEPS) {
            btn.set_sensitive(!entries.is_empty() && (ms > 0 || !at_start));
        }
        let shift = utils::common_shift(imp.history.borrow().saved(), &entries).filter(|ms| *ms != 0);
        let text = shift.map_or_else(
            || "Earlier or later, in small steps".to_string(),
            |ms| format!("Now {} from the saved file", super::auto_sync::seconds(ms)),
        );
        self.update_line_shifts(None);
        if let Some(wide) = self.wide() {
            wide.shift_label.set_tooltip_text(Some(&text));
        }
        if let Some(ref row) = *imp.shift_row.borrow() {
            row.set_subtitle(&text);
        }
    }
}
