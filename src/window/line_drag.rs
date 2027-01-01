//! Lines on the waveform: each one is drawn where its time is, also while the video
//! plays, so a wrong subtitle looks wrong. Only a line that is being synced is drawn
//! elsewhere: where the user drags it (the others show where they would go), or at the
//! playhead of a paused video while its + button waits.

use adw::prelude::*;
use glib::subclass::prelude::ObjectSubclassIsExt;
use gtk::{gdk, glib};

use super::GSubtitlerWindow;

/// Movement (px) that makes a click a drag.
const THRESHOLD: f64 = 4.0;

#[derive(Clone, Copy, Debug)]
pub struct LineDrag {
    line: usize,
    /// Shift of the line when it was taken, and now (ms).
    from: f64,
    by: f64,
    moved: bool,
}

/// Height of the strip with the lines, at the bottom of the waveform.
pub(super) fn strip_height(h: f64) -> f64 {
    (h * 0.18).max(24.0).floor()
}

impl GSubtitlerWindow {
    pub(super) fn setup_line_drag(&self, da: &gtk::DrawingArea) {
        let gesture = gtk::GestureDrag::new();
        gesture.set_button(gdk::BUTTON_PRIMARY);
        let weak = self.downgrade();
        gesture.connect_drag_begin(move |g, x, y| {
            let taken = weak.upgrade().zip(g.widget()).is_some_and(|(win, area)| {
                win.line_drag_begin(x, y, area.width() as f64, area.height() as f64)
            });
            g.set_state(if taken { gtk::EventSequenceState::Claimed } else { gtk::EventSequenceState::Denied });
        });
        let weak = self.downgrade();
        gesture.connect_drag_update(move |g, dx, _| {
            if let Some((win, area)) = weak.upgrade().zip(g.widget()) {
                win.line_drag_update(dx, area.width() as f64);
            }
        });
        let weak = self.downgrade();
        gesture.connect_drag_end(move |_, _, _| {
            if let Some(win) = weak.upgrade() {
                win.line_drag_end();
            }
        });
        da.add_controller(gesture);

        // The hand over a line says that it can be taken
        let motion = gtk::EventControllerMotion::new();
        let weak = self.downgrade();
        motion.connect_motion(move |m, x, y| {
            if let Some((win, area)) = weak.upgrade().zip(m.widget()) {
                let over = win.line_at(x, y, area.width() as f64, area.height() as f64).is_some();
                area.set_cursor_from_name(over.then_some("grab"));
            }
        });
        da.add_controller(motion);
    }

    /// Shift (ms) of a line from its own time while it is being synced.
    pub(super) fn line_shift(&self, line: usize, start_ms: u64, position_ms: f64, paused: bool) -> Option<f64> {
        let imp = self.imp();
        if let Some(d) = imp.line_drag.get().filter(|d| d.line == line && d.moved) {
            return Some(d.by);
        }
        (paused && imp.double_clicked_row.get() == Some(line)).then_some(position_ms - start_ms as f64)
    }

    /// Where the lines would be if the dragged one was dropped now.
    pub(super) fn drag_preview(&self) -> Option<Vec<(u64, u64)>> {
        let d = self.imp().line_drag.get().filter(|d| d.moved)?;
        let entries = self.imp().subtitle_entries.borrow();
        let target = entries.get(d.line)?.start_ms as f64 + d.by;
        self.imp().manual_sync.borrow().preview(&entries, d.line, target.round().max(0.0) as u64)
    }

    /// Position (ms) of the player and whether it is paused.
    pub(super) fn player_position(&self) -> (f64, bool) {
        self.imp().player.try_borrow().map_or((0.0, true), |p| (p.get_time_pos() * 1000.0, p.is_paused()))
    }

    /// The line under the pointer and its shift. The one drawn last is on top.
    fn line_at(&self, x: f64, y: f64, width: f64, height: f64) -> Option<(usize, f64)> {
        let imp = self.imp();
        if !imp.has_video.get() || width <= 0.0 || y < height - strip_height(height) {
            return None;
        }
        let ms = imp.waveform_scroll_ms.get() + x / width * imp.waveform_zoom_ms.get();
        let (position, paused) = self.player_position();
        let entries = imp.subtitle_entries.borrow();
        entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let shift = self.line_shift(i, e.start_ms, position, paused);
                let by = shift.unwrap_or(0.0);
                ((e.start_ms as f64 + by)..=(e.end_ms as f64 + by)).contains(&ms).then_some((i, by, shift.is_some()))
            })
            .max_by_key(|&(i, _, synced)| (synced, i))
            .map(|(i, by, _)| (i, by))
    }

    pub(super) fn line_drag_begin(&self, x: f64, y: f64, width: f64, height: f64) -> bool {
        let Some((line, by)) = self.line_at(x, y, width, height) else { return false };
        self.stop_check(false);
        self.imp().line_drag.set(Some(LineDrag { line, from: by, by, moved: false }));
        true
    }

    pub(super) fn line_drag_update(&self, dx: f64, width: f64) {
        let imp = self.imp();
        let Some(mut d) = imp.line_drag.get().filter(|_| width > 0.0) else { return };
        let Some(start) = imp.subtitle_entries.borrow().get(d.line).map(|e| e.start_ms as f64) else { return };
        if !d.moved {
            if dx.abs() < THRESHOLD {
                return;
            }
            d.moved = true;
            if let Ok(mut p) = imp.player.try_borrow_mut() {
                let _ = p.pause();
            }
        }
        d.by = (d.from + dx * imp.waveform_zoom_ms.get() / width).max(-start);
        imp.line_drag.set(Some(d));
        // The picture follows
        self.request_seek((start + d.by) / 1000.0);
        self.queue_waveform_draw();
    }

    /// Dropped: spoken there, the other lines follow. Only clicked: the line is selected in the list.
    pub(super) fn line_drag_end(&self) {
        let imp = self.imp();
        let Some(d) = imp.line_drag.take() else { return };
        self.select_subtitle_row(d.line as i32);
        let start = imp.subtitle_entries.borrow().get(d.line).map(|e| e.start_ms as f64);
        if let Some(start) = start.filter(|_| d.moved) {
            self.place_line(d.line, (start + d.by).round().max(0.0) as u64);
        }
        self.wake_waveform();
    }
}
