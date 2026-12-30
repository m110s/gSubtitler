//! A computer too weak for the chosen scaling: when at least one frame in ten comes too late
//! for a few seconds, mpv's `fast` profile takes over until the app is closed. Without sound
//! mpv drops nothing and plays slower instead, so the time counts too.

use super::Player;
use gsubtitler_core::app_log;
use std::time::{Duration, Instant};

const PERIOD: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Smoothness {
    /// Start of the period: when, late frames so far, position in the video
    since: Option<(Instant, i64, f64)>,
    /// Bad periods in a row
    bad: u32,
    fast: bool,
}

impl Smoothness {
    /// Pause, seek, another file: the period starts again
    pub fn reset(&mut self) {
        self.since = None;
        self.bad = 0;
    }

    /// Called often while the video plays
    pub fn check(&mut self, p: &Player, position: f64) {
        let Some((since, before, from)) = self.since else {
            self.since = Some((Instant::now(), p.dropped_frames(), position));
            return;
        };
        if since.elapsed() < PERIOD {
            return;
        }
        let elapsed = since.elapsed().as_secs_f64();
        let dropped = p.dropped_frames();
        self.since = Some((Instant::now(), dropped, position));
        let fps = p.get_property_f64("container-fps").unwrap_or(24.).clamp(10., 120.);
        let late = (dropped - before).max(0) as f64 / (fps * elapsed);
        let slow = (1. - (position - from) / elapsed).clamp(0., 1.);
        if late < 0.1 && slow < 0.2 {
            self.bad = 0;
            return;
        }
        self.bad += 1;
        app_log!(
            "[video] {:.0}% of frames too late, {:.0}% slower than it should be ({}, hwdec {})",
            late * 100.,
            slow * 100.,
            p.get_property_str("current-vo").unwrap_or_default(),
            p.get_property_str("hwdec-current").unwrap_or_default()
        );
        // The first period also has the start of the file
        if self.bad >= 2 && !self.fast {
            self.fast = true;
            app_log!("[video] switching to mpv's fast profile");
            p.use_fast_profile();
        }
    }
}
