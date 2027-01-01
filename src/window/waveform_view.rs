//! The waveform card under the video: sound, detected speech and the subtitle lines
//! around the playhead, with the tools below it (zoom, height). It is never empty: the
//! lines are there as soon as a subtitle is open, the sound and the speech join as the
//! analysis delivers them.

use adw::prelude::*;
use glib::subclass::prelude::ObjectSubclassIsExt;
use gtk::{cairo, glib};

use super::GSubtitlerWindow;
use crate::autosync::Fit;

/// Steps of the zoom slider: visible time (ms) and its name.
const ZOOM_LEVELS: [(f64, &str); 8] = [
    (5_000.0, "5 s"),
    (10_000.0, "10 s"),
    (20_000.0, "20 s"),
    (60_000.0, "1 min"),
    (300_000.0, "5 min"),
    (900_000.0, "15 min"),
    (1_800_000.0, "30 min"),
    (3_600_000.0, "1 h"),
];
/// Heights of the card for the toggles N and L.
const HEIGHTS: [i32; 2] = [120, 180];

/// Colour of a line by how the subtitle fits around it (`.fit-*` in style.css for the list).
pub(super) fn fit_color(fit: Option<Fit>) -> (f64, f64, f64) {
    match fit {
        Some(Fit::Good) => (0.20, 0.66, 0.33),
        Some(Fit::Off) => (0.88, 0.28, 0.22),
        Some(Fit::Unsure) => (0.55, 0.55, 0.60),
        // Not analyzed yet
        None => (0.35, 0.55, 0.90),
    }
}

fn set_font(cr: &cairo::Context, size: f64) {
    cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
    cr.set_font_size(size);
}

pub(super) fn offset_label(ms: f64) -> String {
    let sign = if ms >= 0.0 { "+" } else { "−" };
    let abs = ms.abs();
    if abs < 1000.0 {
        format!("{sign}{abs:.0} ms")
    } else if abs < 60_000.0 {
        format!("{sign}{:.1} s", abs / 1000.0)
    } else {
        format!("{sign}{:.0}m {:.0}s", (abs / 60_000.0).floor(), (abs % 60_000.0) / 1000.0)
    }
}

impl GSubtitlerWindow {
    pub(super) fn setup_waveform_tools(&self, builder: &gtk::Builder) {
        let (zoom, large) = {
            let s = crate::settings::SETTINGS.lock().unwrap();
            (s.waveform_zoom, s.waveform_large)
        };
        let scale = builder.object::<gtk::Scale>("waveform_zoom_scale").unwrap();
        let label = builder.object::<gtk::Label>("waveform_zoom_label").unwrap();
        let zoom_cell = self.imp().waveform_zoom_ms.clone();
        let set_zoom = move |value: f64| {
            let level = (value.round().max(0.0) as usize).min(ZOOM_LEVELS.len() - 1);
            zoom_cell.set(ZOOM_LEVELS[level].0);
            label.set_text(ZOOM_LEVELS[level].1);
            level
        };
        scale.set_range(0.0, ZOOM_LEVELS.len() as f64 - 1.0);
        scale.set_value(zoom as f64);
        set_zoom(zoom as f64);
        let weak = self.downgrade();
        scale.connect_value_changed(move |s| {
            let level = set_zoom(s.value());
            // Written to the file when the window closes
            crate::settings::SETTINGS.lock().unwrap().waveform_zoom = level as u8;
            if let Some(win) = weak.upgrade() {
                win.queue_waveform_draw();
            }
        });
        if let Some(ref da) = *self.imp().waveform_drawing_area.borrow() {
            let wheel = gtk::EventControllerScroll::new(
                gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::DISCRETE,
            );
            let scale = scale.clone();
            wheel.connect_scroll(move |_, _, dy| {
                if dy != 0.0 {
                    scale.set_value(scale.value().round() + dy.signum());
                }
                glib::Propagation::Stop
            });
            da.add_controller(wheel);
        }

        let card = builder.object::<gtk::Frame>("waveform_area").unwrap();
        let group = builder.object::<adw::ToggleGroup>("waveform_height_group").unwrap();
        let level = usize::from(large);
        card.set_height_request(HEIGHTS[level]);
        group.set_active(level as u32);
        group.connect_active_notify(move |g| {
            let level = (g.active() as usize).min(HEIGHTS.len() - 1);
            card.set_height_request(HEIGHTS[level]);
            crate::settings::SETTINGS.lock().unwrap().waveform_large = level == 1;
        });
    }

    pub(super) fn queue_waveform_draw(&self) {
        let imp = self.imp();
        for da in [&imp.waveform_drawing_area, &imp.film_map] {
            if let Some(ref da) = *da.borrow() {
                da.queue_draw();
            }
        }
    }

    pub(super) fn draw_waveform(&self, da: &gtk::DrawingArea, cr: &cairo::Context, width: i32, height: i32) {
        let imp = self.imp();
        let (w, h) = (width as f64, height as f64);
        let fg = da.color();
        let ink = |alpha: f64| cr.set_source_rgba(fg.red() as f64, fg.green() as f64, fg.blue() as f64, alpha);
        let message = |text: &str, center: f64, y: f64| {
            set_font(cr, 13.0);
            ink(0.6);
            if let Ok(size) = cr.text_extents(text) {
                cr.move_to((center - size.width() / 2.0).round(), y);
                let _ = cr.show_text(text);
            }
        };
        if !imp.has_video.get() {
            message("Open a video to see its sound here", w / 2.0, h / 2.0 + 4.0);
            return;
        }

        let window_ms = imp.waveform_zoom_ms.get();
        let scroll = imp.waveform_scroll_ms.get();
        let x_of = |ms: f64| (ms - scroll) / window_ms * w;

        // Zones: sound, speech, lines (the lines need room for their text)
        let sub_h = super::line_drag::strip_height(h);
        let vad_h = (h * 0.12).floor();
        let amp_h = h - sub_h - vad_h;
        let sub_y = amp_h + vad_h;
        ink(0.10);
        cr.set_line_width(1.0);
        for y in [amp_h, sub_y] {
            cr.move_to(0.0, y + 0.5);
            cr.line_to(w, y + 0.5);
        }
        let _ = cr.stroke();

        // Sound
        match *imp.waveform_data.lock().unwrap() {
            Some(ref data) => {
                let peaks = data.peaks_for_range(scroll, scroll + window_ms, width as usize);
                let middle = amp_h / 2.0;
                let scale = middle * 0.92 / (data.max_peak as f64).max(0.001);
                ink(0.62);
                for (x, (lo, hi)) in peaks.iter().enumerate() {
                    // Nothing before the start and after the end of the video
                    let ms = scroll + x as f64 / w * window_ms;
                    if ms < 0.0 || ms > data.duration_ms as f64 {
                        continue;
                    }
                    let top = (middle - *hi as f64 * scale).max(0.0);
                    let bottom = (middle - *lo as f64 * scale).min(amp_h);
                    cr.rectangle(x as f64, top, 1.0, (bottom - top).max(1.0));
                }
                let _ = cr.fill();
            }
            None if imp.waveform_loading.load(std::sync::atomic::Ordering::Relaxed) => {
                message("Reading the sound…", w * 0.75, amp_h / 2.0 + 4.0);
            }
            // Beside the playhead
            None if imp.analysis_error.borrow().is_some() => message("The sound could not be read", w * 0.75, amp_h / 2.0 + 4.0),
            None => message("The sound is shown here after the analysis", w * 0.75, amp_h / 2.0 + 4.0),
        }

        // Speech, darker = more certain
        if let Some(ref vad) = *imp.vad_segments.lock().unwrap() {
            for seg in vad {
                let (x0, x1) = (x_of(seg.start_ms as f64), x_of(seg.end_ms as f64));
                if x1 < 0.0 || x0 > w {
                    continue;
                }
                if seg.confidence > 0.80 {
                    cr.set_source_rgba(0.08, 0.25, 0.82, 0.90);
                } else if seg.confidence > 0.55 {
                    cr.set_source_rgba(0.18, 0.45, 0.90, 0.80);
                } else {
                    cr.set_source_rgba(0.35, 0.65, 1.00, 0.65);
                }
                cr.rectangle(x0.max(-1.0), amp_h + 2.0, (x1.min(w + 1.0) - x0.max(-1.0)).max(2.0), vad_h - 3.0);
                let _ = cr.fill();
            }
        }

        self.draw_ruler(cr, w, &ink);

        // Lines, each at its own time; the marked one is the line being spoken while the
        // video plays, else the selected one
        let selected = usize::try_from(imp.waveform_selected_idx.get()).ok();
        let (position, paused) = self.player_position();
        let accent = adw::StyleManager::default().accent_color().to_rgba();
        let mut labels = Vec::new();
        let entries = imp.subtitle_entries.borrow();
        let fit = imp.line_fit.borrow();
        let preview = self.drag_preview();
        let manual = imp.manual_sync.borrow();
        set_font(cr, 11.0);
        let shifted = entries.iter().enumerate().map(|(i, e)| (i, e, self.line_shift(i, e.start_ms, position, paused)));
        // Those being synced on top
        let (synced, others): (Vec<_>, Vec<_>) = shifted.partition(|(_, _, shift)| shift.is_some());
        for (i, e, shift) in others.into_iter().chain(synced) {
            let by = shift.unwrap_or(0.0);
            let (x0, x1) = match preview.as_ref().filter(|_| shift.is_none()) {
                Some(p) => (x_of(p[i].0 as f64), x_of(p[i].1 as f64)),
                None => (x_of(e.start_ms as f64 + by), x_of(e.end_ms as f64 + by)),
            };
            if x1 < 0.0 || x0 > w {
                continue;
            }
            let block = (x1 - x0).max(2.0);
            let spoken = (e.start_ms as f64..e.end_ms as f64).contains(&position);
            if shift.is_some() || if paused { selected == Some(i) } else { spoken } {
                cr.set_source_rgb(0.93, 0.52, 0.05);
            } else {
                let (r, g, b) = fit_color(fit.get(i).copied());
                cr.set_source_rgba(r, g, b, 0.90);
            }
            // A line being moved, and those placed before with how far they went
            let placed = manual.find(i);
            if let Some(by) = shift.filter(|by| by.abs() > 1.0).or(placed.map(|p| p.shift_ms() as f64)) {
                labels.push((x0, by));
            }
            // A hairline between lines that touch
            cr.rectangle(x0, sub_y + 2.0, (block - 1.0).max(1.5), sub_h - 3.0);
            if block > 24.0 {
                let _ = cr.fill_preserve();
                let _ = cr.save();
                cr.clip();
                cr.set_source_rgb(1.0, 1.0, 1.0);
                cr.move_to(x0.max(0.0) + 5.0, sub_y + sub_h / 2.0 + 4.5);
                let text = crate::utils::strip_html_tags(&e.text).replace(['\n', '\r'], " ");
                let _ = cr.show_text(&text.chars().take(200).collect::<String>());
                let _ = cr.restore();
            } else {
                let _ = cr.fill();
            }
            if placed.is_some() {
                // Its pin
                cr.set_source_rgb(accent.red() as f64, accent.green() as f64, accent.blue() as f64);
                cr.rectangle(x0 - 1.0, 36.0, 2.0, h - 37.0);
                let _ = cr.fill();
            }
        }

        // Playhead: in the middle, except while a line is dragged
        let x = if imp.line_drag.get().is_some() { x_of(position) } else { w / 2.0 }.floor() + 0.5;
        cr.set_source_rgb(1.0, 0.55, 0.0);
        cr.move_to(x - 8.0, 0.0);
        cr.line_to(x + 8.0, 0.0);
        cr.line_to(x, 12.0);
        cr.close_path();
        let _ = cr.fill();
        cr.set_line_width(1.5);
        cr.move_to(x, 12.0);
        cr.line_to(x, h);
        let _ = cr.stroke();
        // How far the lines synced by hand are from their old time
        set_font(cr, 12.0);
        for (x, by) in labels {
            let label = offset_label(by);
            let text_w = cr.text_extents(&label).map_or(0.0, |t| t.width()).ceil();
            let left = (if by >= 0.0 { x + 8.0 } else { x - text_w - 20.0 }).round();
            cr.set_source_rgb(accent.red() as f64, accent.green() as f64, accent.blue() as f64);
            cr.rectangle(left, 17.0, text_w + 12.0, 19.0);
            let _ = cr.fill();
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.move_to(left + 6.0, 31.0);
            let _ = cr.show_text(&label);
        }
    }

    /// Times along the top.
    fn draw_ruler(&self, cr: &cairo::Context, w: f64, ink: &dyn Fn(f64)) {
        const STEPS: [f64; 12] = [1., 2., 5., 10., 15., 30., 60., 120., 300., 600., 900., 1800.];
        let imp = self.imp();
        let (window, scroll) = (imp.waveform_zoom_ms.get() / 1000.0, imp.waveform_scroll_ms.get() / 1000.0);
        let end = imp.player.try_borrow().map_or(0.0, |p| p.get_duration());
        let step = STEPS.into_iter().find(|s| s / window * w >= 90.0).unwrap_or(3600.0);
        set_font(cr, 10.0);
        let mut t = (scroll / step).ceil().max(0.0) * step;
        while t < scroll + window && t <= end {
            let x = (t - scroll) / window * w;
            let label = super::check::clock((t * 1000.0) as u64);
            let text_w = cr.text_extents(&label).map_or(0.0, |s| s.width());
            // Not under the playhead's triangle
            if (x - w / 2.0).abs() > text_w / 2.0 + 14.0 {
                ink(0.55);
                cr.move_to((x - text_w / 2.0).round(), 11.0);
                let _ = cr.show_text(&label);
            }
            t += step;
        }
    }
}
