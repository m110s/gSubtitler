//! "Check": a few lines spread over the video (`autosync::check_spots`), each a button
//! that plays the seconds around its line and stops. After a sync in parts every part
//! has its own spot. Also works before a sync, to hear whether one is needed.

use adw::prelude::*;
use glib::subclass::prelude::ObjectSubclassIsExt;
use gtk::glib;

use super::GSubtitlerWindow;

/// Buttons in one row.
const COLUMNS: i32 = 3;
/// Seconds played before the line starts and after it ends.
const LEAD_IN: f64 = 1.5;
const LEAD_OUT: f64 = 1.0;
/// Shortest time played from the start of the line.
const MIN_PLAY: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    /// Index of the line.
    line: usize,
    start_ms: u64,
    end_ms: u64,
}

/// A spot being played.
#[derive(Clone, Copy, Debug)]
pub struct Playing {
    spot: usize,
    /// Tells a new run from the one an old timer still follows.
    run: u32,
    from: f64,
    until: f64,
    /// The seek arrived (until then the player reports the old position).
    started: bool,
}

fn clock(ms: u64) -> String {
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
        let spots: Vec<Spot> = if imp.has_video.get() {
            let entries = imp.subtitle_entries.borrow();
            crate::autosync::check_spots(&entries, &self.synced_part_starts())
                .into_iter()
                .map(|line| Spot { line, start_ms: entries[line].start_ms, end_ms: entries[line].end_ms })
                .collect()
        } else {
            Vec::new()
        };
        if let Some(ref section) = *imp.check_section.borrow() {
            section.set_visible(!spots.is_empty());
        }
        if *imp.check_spots.borrow() == spots {
            return;
        }
        imp.check_playing.set(None);
        let Some(ref grid) = *imp.check_grid.borrow() else { return };
        while let Some(child) = grid.first_child() {
            grid.remove(&child);
        }
        for (i, spot) in spots.iter().enumerate() {
            let content = adw::ButtonContent::builder()
                .label(clock(spot.start_ms))
                .icon_name("gsubtitler-play-symbolic")
                .build();
            let btn = gtk::Button::builder()
                .child(&content)
                .css_classes(["check-spot"])
                .tooltip_text(format!("Play line {}", spot.line + 1))
                .build();
            let weak = self.downgrade();
            btn.connect_clicked(move |_| {
                if let Some(win) = weak.upgrade() {
                    win.play_check_spot(i);
                }
            });
            grid.attach(&btn, i as i32 % COLUMNS, i as i32 / COLUMNS, 1, 1);
        }
        imp.check_spots.replace(spots);
    }

    fn play_check_spot(&self, i: usize) {
        let imp = self.imp();
        if imp.check_playing.get().is_some_and(|p| p.spot == i) {
            self.stop_check(true);
            return;
        }
        let Some(spot) = imp.check_spots.borrow().get(i).copied() else { return };
        self.stop_check(false);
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
        self.set_spot_icon(i, "gsubtitler-pause-symbolic");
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
    fn stop_check(&self, pause: bool) {
        let imp = self.imp();
        let Some(playing) = imp.check_playing.take() else { return };
        if pause {
            if let Ok(mut p) = imp.player.try_borrow_mut() {
                let _ = p.pause();
            }
        }
        self.set_spot_icon(playing.spot, "gsubtitler-check-symbolic");
    }

    fn set_spot_icon(&self, i: usize, icon: &str) {
        let Some(grid) = self.imp().check_grid.borrow().clone() else { return };
        if let Some(content) = grid
            .child_at(i as i32 % COLUMNS, i as i32 / COLUMNS)
            .and_downcast::<gtk::Button>()
            .and_then(|b| b.child())
            .and_downcast::<adw::ButtonContent>()
        {
            content.set_icon_name(icon);
        }
    }
}
