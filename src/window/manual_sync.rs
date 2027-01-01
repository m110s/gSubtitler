//! Manual sync, the fourth choice of the Sync card (`gsubtitler_core::manual_sync`): a line
//! dropped on the waveform, or put at the playhead with the + in the list, takes all the
//! others with it at once. Needs no button; the card switches to Manual on its own.

use adw::prelude::*;
use gtk::glib::subclass::prelude::ObjectSubclassIsExt;

use super::auto_sync::{seconds, shifts_text, Pick};
use super::GSubtitlerWindow;

const LABEL: &str = "Manual Sync";

/// Scrolls the card until `row` is in sight.
fn show_in_card(row: &adw::ActionRow) {
    let Some(view) = row.ancestor(gtk::Viewport::static_type()).and_downcast::<gtk::Viewport>() else { return };
    let (Some(adj), Some(b)) = (view.vadjustment(), view.child().and_then(|c| row.compute_bounds(&c))) else { return };
    // With a bit of the margin
    adj.clamp_page(f64::from(b.y()) - 8.0, f64::from(b.y() + b.height()) + 8.0);
}

impl GSubtitlerWindow {
    /// "+": the line is spoken at the playhead.
    pub(super) fn place_line_at_playhead(&self, line: usize) {
        if !self.imp().has_video.get() {
            self.show_toast("Load a video first");
            return;
        }
        self.place_line(line, self.player_position().0.round().max(0.0) as u64);
    }

    /// "This line is spoken at `target_ms`".
    pub(super) fn place_line(&self, line: usize, target_ms: u64) {
        let imp = self.imp();
        if line >= imp.subtitle_entries.borrow().len() {
            return;
        }
        let placed = imp.manual_sync.borrow_mut().place(&imp.subtitle_entries.borrow(), line, target_ms);
        match placed {
            Ok(lines) => {
                app_log!("[sync] line {} placed at {}", line + 1, crate::utils::format_srt_time(target_ms));
                imp.sync_pick.set(Pick::Manual);
                self.show_manual_lines(lines);
            }
            Err(other) => {
                self.queue_waveform_draw();
                self.show_toast(&format!("Lines {} and {} would change places", line.min(other) + 1, line.max(other) + 1));
            }
        }
    }

    /// "−": the other placed lines decide where this one is.
    pub(super) fn release_line(&self, line: usize) {
        let lines = self.imp().manual_sync.borrow_mut().release(line);
        if let Some(lines) = lines {
            app_log!("[sync] line {} let go", line + 1);
            self.show_manual_lines(lines);
        }
    }

    fn show_manual_lines(&self, lines: Vec<crate::utils::SubtitleEntry>) {
        let imp = self.imp();
        imp.double_clicked_row.set(None);
        // In a low window the row Manual can be below the edge of the card
        if let Some((_, row, ..)) = imp.auto_sync_rows.borrow().iter().find(|r| r.0 == Pick::Manual) {
            show_in_card(row);
        }
        let changed = *imp.subtitle_entries.borrow() != lines;
        imp.subtitle_entries.replace(lines);
        self.remember_manual_lines();
        if changed {
            self.write_temp_and_reload_mpv();
        }
        self.mark_subtitle_modified(LABEL);
        // Redraws every row and runs the quality checks
        self.refresh_all_lines();
        if changed {
            let text = match self.placed_shifts()[..] {
                [] => "Lines are back where they were".to_string(),
                [by] => format!("All lines {}", seconds(by)),
                ref more => format!("Synced between {} lines", more.len()),
            };
            self.show_undo_toast(&text);
        }
    }

    fn placed_shifts(&self) -> Vec<i64> {
        self.imp().manual_sync.borrow().placed().iter().map(|p| p.shift_ms()).collect()
    }

    /// Title and subtitle of the card while lines are placed.
    pub(super) fn manual_summary(&self) -> Option<(String, String)> {
        let shifts = self.placed_shifts();
        match shifts[..] {
            [] => None,
            [by] => {
                let line = self.imp().manual_sync.borrow().placed()[0].line + 1;
                Some((format!("Shifted by {}", seconds(by)), format!("All lines move with line {line}")))
            }
            _ => Some((format!("Synced between {} lines", shifts.len()), shifts_text(&shifts))),
        }
    }

    /// Value and subtitle of the row Manual.
    pub(super) fn manual_row_text(&self) -> (String, &'static str) {
        match self.placed_shifts()[..] {
            [] => ("–".into(), "Drag a line on the waveform"),
            [by] => (seconds(by), "One line: all move the same"),
            ref more => (format!("{} lines", more.len()), "Even between the placed lines"),
        }
    }

    /// The lines changed (`edit`: by the user, not by undo or auto sync): which of them
    /// are still placed?
    pub(super) fn manual_sync_lines_changed(&self, edit: bool) {
        let imp = self.imp();
        let placed = || imp.manual_sync.borrow().placed().iter().map(|p| p.line).collect::<Vec<_>>();
        let before = placed();
        imp.manual_sync.borrow_mut().follow(&imp.subtitle_entries.borrow(), edit);
        self.refresh_placed_rows(before, placed());
    }

    /// Auto sync starts over from the lines as they are.
    pub(super) fn release_all_lines(&self) {
        let imp = self.imp();
        let before = imp.manual_sync.borrow().placed().iter().map(|p| p.line).collect();
        imp.manual_sync.borrow_mut().release_all();
        self.refresh_placed_rows(before, Vec::new());
    }

    fn refresh_placed_rows(&self, before: Vec<usize>, now: Vec<usize>) {
        if before != now {
            for line in before.into_iter().chain(now) {
                self.refresh_subtitle_row(line);
            }
        }
    }

    /// Another subtitle.
    pub(super) fn reset_manual_sync(&self) {
        let imp = self.imp();
        imp.manual_sync.take();
        imp.double_clicked_row.set(None);
        imp.sync_pick.set(Pick::default());
    }
}
