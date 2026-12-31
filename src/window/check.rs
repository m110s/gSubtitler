//! "Check": six lines spread over the video (`autosync::check_spots`), marks on the film
//! map (film_map.rs) that play the seconds around their line and stop. After a sync in
//! parts every part has its own spot. Also works before a sync, to hear whether one is
//! needed.

use glib::prelude::*;
use glib::subclass::prelude::ObjectSubclassIsExt;
use gtk::glib;

use super::GSubtitlerWindow;

/// Seconds played before the line starts and after it ends.
const LEAD_IN: f64 = 1.5;
const LEAD_OUT: f64 = 1.0;
/// Shortest time played from the start of the line.
const MIN_PLAY: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    /// Index of the line.
    pub line: usize,
    pub start_ms: u64,
    end_ms: u64,
    /// Already played.
    pub checked: bool,
}

/// A spot being played.
#[derive(Clone, Copy, Debug)]
pub struct Playing {
    pub spot: usize,
    /// Tells a new run from the one an old timer still follows.
    run: u32,
    from: f64,
    until: f64,
    /// The seek arrived (until then the player reports the old position).
    started: bool,
}

pub(super) fn clock(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

impl GSubtitlerWindow {
    /// New lines or times → new spots. Unchanged spots keep their "checked" mark.
    pub(super) fn update_check_spots(&self) {
        let imp = self.imp();
        let old = imp.check_spots.borrow().clone();
        let spots: Vec<Spot> = if imp.has_video.get() {
            let entries = imp.subtitle_entries.borrow();
            crate::autosync::check_spots(&entries, &self.synced_part_starts())
                .into_iter()
                .map(|line| {
                    let spot = Spot {
                        line,
                        start_ms: entries[line].start_ms,
                        end_ms: entries[line].end_ms,
                        checked: true,
                    };
                    Spot { checked: old.contains(&spot), ..spot }
                })
                .collect()
        } else {
            Vec::new()
        };
        if old != spots {
            imp.check_playing.set(None);
            imp.check_spots.replace(spots);
        }
        self.queue_waveform_draw();
    }

    pub(super) fn play_check_spot(&self, i: usize) {
        let imp = self.imp();
        if imp.check_playing.get().is_some_and(|p| p.spot == i) {
            self.stop_check(true);
            return;
        }
        let Some(spot) = imp.check_spots.borrow().get(i).copied() else { return };
        self.stop_check(false);
        // Stays large for the other spots; F9 or a double click makes it small again
        self.set_large_video(true);
        // Heard where it is, not at the playhead
        self.clear_add_button();
        self.select_subtitle_row(spot.line as i32);
        let start = spot.start_ms as f64 / 1000.0;
        let from = (start - LEAD_IN).max(0.0);
        let until = (spot.end_ms as f64 / 1000.0 + LEAD_OUT).max(start + MIN_PLAY);
        self.request_seek(from);
        if let Ok(mut p) = imp.player.try_borrow_mut() {
            let _ = p.play();
        }
        let run = imp.check_run.get().wrapping_add(1);
        imp.check_run.set(run);
        imp.check_playing.set(Some(Playing { spot: i, run, from, until, started: false }));
        self.queue_waveform_draw();
        self.follow_check(run);
    }

    /// Follows the position while a spot plays; ends with it.
    fn follow_check(&self, run: u32) {
        /// Ticks to wait for the seek.
        const SEEK_TICKS: u32 = 50;
        let weak = self.downgrade();
        let mut ticks = 0;
        glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            let Some(win) = weak.upgrade() else { return glib::ControlFlow::Break };
            let imp = win.imp();
            let Some(mut playing) = imp.check_playing.get().filter(|p| p.run == run) else {
                return glib::ControlFlow::Break;
            };
            let Ok((position, paused)) = imp.player.try_borrow().map(|p| (p.get_time_pos(), p.is_paused())) else {
                return glib::ControlFlow::Continue;
            };
            let inside = position >= playing.from - 0.5 && position < playing.until;
            ticks += 1;
            if !playing.started && ticks > SEEK_TICKS {
                win.stop_check(false);
                return glib::ControlFlow::Break;
            }
            if !playing.started {
                playing.started = inside;
                imp.check_playing.set(Some(playing));
                return glib::ControlFlow::Continue;
            }
            // The end, or the user took over (paused, or went elsewhere in the video)
            let reached_end = position >= playing.until && position < playing.until + 1.0;
            if paused || !inside {
                win.stop_check(reached_end);
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
    }

    /// Ends the running spot; `pause` stops the video too.
    pub(super) fn stop_check(&self, pause: bool) {
        let imp = self.imp();
        let Some(playing) = imp.check_playing.take() else { return };
        if pause {
            if let Ok(mut p) = imp.player.try_borrow_mut() {
                let _ = p.pause();
            }
        }
        if let Some(spot) = imp.check_spots.borrow_mut().get_mut(playing.spot) {
            spot.checked = true;
        }
        self.queue_waveform_draw();
    }
}
