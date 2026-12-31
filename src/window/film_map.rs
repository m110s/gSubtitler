//! The film map under the player: the whole video with every line, coloured by how the
//! subtitle fits the speech there (`autosync::local_fit`), and the spots to check
//! (check.rs). A click on a spot plays it, anywhere else moves the video there.

use adw::prelude::*;
use glib::subclass::prelude::ObjectSubclassIsExt;
use gtk::{cairo, glib};
use std::rc::Rc;

use super::waveform_view::fit_color;
use super::GSubtitlerWindow;
use crate::autosync::{Fit, SpeechMap};

/// Space left and right of the band, so that marks at the ends are whole.
const EDGE: f64 = 12.0;
/// The marks are above this, the lines below.
const MARKS_H: f64 = 20.0;

/// How much of the subtitle fits, in lines.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct FitShare {
    pub good: usize,
    pub off: usize,
    pub all: usize,
}

impl GSubtitlerWindow {
    pub(super) fn setup_film_map(&self, builder: &gtk::Builder) {
        let imp = self.imp();
        let Some(da) = builder.object::<gtk::DrawingArea>("film_map") else { return };
        let weak = self.downgrade();
        da.set_draw_func(move |da, cr, w, h| {
            if let Some(win) = weak.upgrade() {
                win.draw_film_map(da, cr, w as f64, h as f64);
            }
        });

        // Press on a spot = play it; elsewhere = go there, also while dragging
        let drag = gtk::GestureDrag::new();
        let weak = self.downgrade();
        drag.connect_drag_begin(move |g, x, y| {
            let Some(win) = weak.upgrade() else { return };
            match win.spot_at(x, y) {
                Some(i) => {
                    win.play_check_spot(i);
                    g.set_state(gtk::EventSequenceState::Denied);
                }
                None => win.seek_on_map(x),
            }
        });
        let weak = self.downgrade();
        drag.connect_drag_update(move |g, dx, _| {
            if let (Some(win), Some((x, _))) = (weak.upgrade(), g.start_point()) {
                win.seek_on_map(x + dx);
            }
        });
        da.add_controller(drag);

        let hover = gtk::EventControllerMotion::new();
        hover.connect_motion(|c, _, _| {
            if let Some(w) = c.widget() {
                w.set_cursor_from_name(Some("pointer"));
            }
        });
        da.add_controller(hover);
        da.set_has_tooltip(true);
        let weak = self.downgrade();
        da.connect_query_tooltip(move |_, x, y, _, tip| {
            let text = weak.upgrade().and_then(|win| win.map_tooltip(x as f64, y as f64));
            tip.set_text(text.as_deref());
            text.is_some()
        });
        imp.film_map.replace(Some(da));

        if let Some(btn) = builder.object::<gtk::Button>("next_mismatch_btn") {
            let weak = self.downgrade();
            btn.connect_clicked(move |_| {
                if let Some(win) = weak.upgrade() {
                    win.go_to_next_mismatch();
                }
            });
            imp.next_mismatch_btn.replace(Some(btn));
        }
    }

    /// The video's length in ms, 0 without a video.
    fn map_length(&self) -> f64 {
        let imp = self.imp();
        if !imp.has_video.get() {
            return 0.0;
        }
        imp.player.try_borrow().map_or(0.0, |p| p.get_duration() * 1000.0)
    }

    fn map_x(&self, ms: f64) -> f64 {
        let width = self.imp().film_map.borrow().as_ref().map_or(0, |d| d.width()) as f64;
        EDGE + ms / self.map_length().max(1.0) * (width - 2.0 * EDGE)
    }

    fn map_ms(&self, x: f64) -> f64 {
        let width = self.imp().film_map.borrow().as_ref().map_or(0, |d| d.width()) as f64;
        ((x - EDGE) / (width - 2.0 * EDGE).max(1.0)).clamp(0.0, 1.0) * self.map_length()
    }

    fn spot_at(&self, x: f64, y: f64) -> Option<usize> {
        if y > MARKS_H + 2.0 || self.map_length() <= 0.0 {
            return None;
        }
        let spots = self.imp().check_spots.borrow();
        (0..spots.len())
            .map(|i| (i, (self.map_x(spots[i].start_ms as f64) - x).abs()))
            .filter(|(_, d)| *d <= 12.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    fn seek_on_map(&self, x: f64) {
        self.stop_check(false);
        self.request_seek(self.map_ms(x) / 1000.0);
    }

    fn map_tooltip(&self, x: f64, y: f64) -> Option<String> {
        if self.map_length() <= 0.0 {
            return None;
        }
        let imp = self.imp();
        if let Some(i) = self.spot_at(x, y) {
            let spot = imp.check_spots.borrow()[i];
            return Some(format!("Check at {}: plays line {}", super::check::clock(spot.start_ms), spot.line + 1));
        }
        let ms = self.map_ms(x);
        let entries = imp.subtitle_entries.borrow();
        let fit = imp.line_fit.borrow();
        let near = entries
            .iter()
            .enumerate()
            .min_by_key(|(_, e)| (e.start_ms as f64 - ms).abs() as u64)
            .filter(|(_, e)| (e.start_ms as f64 - ms).abs() < 60_000.0)
            .and_then(|(i, _)| fit.get(i));
        let time = super::check::clock(ms as u64);
        Some(match near {
            Some(Fit::Good) => format!("{time}: the text fits the speech"),
            Some(Fit::Off) => format!("{time}: the text does not fit the speech"),
            Some(Fit::Unsure) => format!("{time}: too little clear speech to tell"),
            None => time,
        })
    }

    fn draw_film_map(&self, da: &gtk::DrawingArea, cr: &cairo::Context, w: f64, h: f64) {
        let imp = self.imp();
        let fg = da.color();
        let ink = |alpha: f64| cr.set_source_rgba(fg.red() as f64, fg.green() as f64, fg.blue() as f64, alpha);
        let (top, bottom) = (MARKS_H + 2.0, h - 6.0);
        ink(0.08);
        cr.rectangle(EDGE, top, w - 2.0 * EDGE, bottom - top);
        let _ = cr.fill();
        if self.map_length() <= 0.0 {
            return;
        }

        let fit = imp.line_fit.borrow();
        for (i, e) in imp.subtitle_entries.borrow().iter().enumerate() {
            let (x0, x1) = (self.map_x(e.start_ms as f64), self.map_x(e.end_ms as f64));
            if x0 > w - EDGE {
                continue;
            }
            let (r, g, b) = fit_color(fit.get(i).copied());
            cr.set_source_rgba(r, g, b, 0.85);
            cr.rectangle(x0, top + 1.0, (x1.min(w - EDGE) - x0).max(1.0), bottom - top - 2.0);
            let _ = cr.fill();
        }

        // Spots: play, playing, checked
        let playing = imp.check_playing.get().map(|p| p.spot);
        let accent = adw::StyleManager::default().accent_color().to_rgba();
        for (i, spot) in imp.check_spots.borrow().iter().enumerate() {
            let x = self.map_x(spot.start_ms as f64).round();
            let y = MARKS_H / 2.0 + 1.0;
            cr.set_source_rgb(accent.red() as f64, accent.green() as f64, accent.blue() as f64);
            if playing == Some(i) {
                cr.rectangle(x - 5.0, y - 6.0, 4.0, 12.0);
                cr.rectangle(x + 1.0, y - 6.0, 4.0, 12.0);
                let _ = cr.fill();
            } else if spot.checked {
                let (r, g, b) = fit_color(Some(Fit::Good));
                cr.set_source_rgb(r, g, b);
                cr.set_line_width(2.5);
                cr.move_to(x - 6.0, y);
                cr.line_to(x - 2.0, y + 4.5);
                cr.line_to(x + 6.0, y - 5.0);
                let _ = cr.stroke();
            } else {
                cr.move_to(x - 4.5, y - 6.5);
                cr.line_to(x + 6.5, y);
                cr.line_to(x - 4.5, y + 6.5);
                cr.close_path();
                let _ = cr.fill();
            }
        }

        // The part the waveform shows
        let from = self.map_x(imp.waveform_scroll_ms.get().max(0.0));
        let to = self.map_x((imp.waveform_scroll_ms.get() + imp.waveform_zoom_ms.get()).min(self.map_length()));
        let (from, to) = if to - from < 6.0 { ((from + to) / 2.0 - 3.0, (from + to) / 2.0 + 3.0) } else { (from, to) };
        cr.set_source_rgb(1.0, 0.55, 0.0);
        cr.set_line_width(2.0);
        cr.rectangle(from.round(), top - 2.0, (to - from).round(), bottom - top + 4.0);
        let _ = cr.stroke();
    }

    /// The speech changed: `None` while there is none.
    pub(super) fn update_speech_map(&self) {
        let imp = self.imp();
        let map = imp.vad_segments.lock().unwrap().as_deref().and_then(SpeechMap::new);
        imp.speech_map.replace(map.map(Rc::new));
        self.update_line_fit();
    }

    /// The lines or the speech changed: judge every line again (a few ms).
    pub(super) fn update_line_fit(&self) {
        let imp = self.imp();
        let fit = match *imp.speech_map.borrow() {
            Some(ref speech) => {
                let subs: Vec<(u64, u64)> =
                    imp.subtitle_entries.borrow().iter().map(|e| (e.start_ms, e.end_ms)).collect();
                crate::autosync::local_fit(&subs, speech)
            }
            None => Vec::new(),
        };
        if let Some(ref btn) = *imp.next_mismatch_btn.borrow() {
            btn.set_sensitive(fit.contains(&Fit::Off));
        }
        imp.line_fit.replace(fit);
        self.queue_waveform_draw();
    }

    /// `None` before the analysis.
    pub(super) fn fit_share(&self) -> Option<FitShare> {
        let fit = self.imp().line_fit.borrow();
        (!fit.is_empty()).then(|| FitShare {
            good: fit.iter().filter(|f| **f == Fit::Good).count(),
            off: fit.iter().filter(|f| **f == Fit::Off).count(),
            all: fit.len(),
        })
    }

    /// To the start of the next part that does not fit, from the playhead on (or from the
    /// last one it went to: the seek may still be running); after the last one again to
    /// the first.
    fn go_to_next_mismatch(&self) {
        let imp = self.imp();
        let position = imp.player.try_borrow().map_or(0.0, |p| p.get_time_pos() * 1000.0);
        let next = {
            let (fit, entries) = (imp.line_fit.borrow(), imp.subtitle_entries.borrow());
            let starts: Vec<usize> = (0..fit.len().min(entries.len()))
                .filter(|&i| fit[i] == Fit::Off && (i == 0 || fit[i - 1] != Fit::Off))
                .collect();
            let selected = usize::try_from(imp.waveform_selected_idx.get()).ok().filter(|i| starts.contains(i));
            let position = selected.map_or(position, |i| entries[i].start_ms as f64);
            starts
                .iter()
                .find(|&&i| entries[i].start_ms as f64 > position + 200.0)
                .or(starts.first())
                .map(|&i| (i, entries[i].start_ms))
        };
        if let Some((line, start)) = next {
            self.stop_check(false);
            self.select_subtitle_row(line as i32);
            self.request_seek(start as f64 / 1000.0 + 0.05);
        }
    }
}
