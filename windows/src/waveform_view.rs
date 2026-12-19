//! Waveform (Linux: GtkDrawingArea #waveform_drawing_area): the playhead stays in the
//! middle, the visible window is the zoom level. Zones: amplitude, VAD speech (blue by
//! confidence), subtitle blocks (selected amber and draggable, playing green, the rest
//! coloured by how well they start on speech). Dragging the selected block seeks the
//! video; the offset is the orange marker's label.

use crate::AppView;
use crate::fluent::Fluent;
use gpui_kit::*;

fn rgba(r: f32, g: f32, b: f32, a: f32) -> Hsla {
    Rgba { r, g, b, a }.into()
}

/// "+76ms", "-1.2s", "+2m05s"
pub fn offset_label(ms: f64) -> String {
    let sign = if ms >= 0. { "+" } else { "-" };
    let abs = ms.abs();
    if abs < 1000. {
        format!("{}{:.0}ms", sign, abs)
    } else if abs < 60_000. {
        format!("{}{:.1}s", sign, abs / 1000.)
    } else {
        format!("{}{}m{:.0}s", sign, (abs / 60_000.).floor() as u32, (abs % 60_000.) / 1000.)
    }
}

impl AppView {
    pub fn render_waveform(&self, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        let mode = self.sync_mode;
        let data = self.wf.data.clone();
        let vad = self.wf.vad.clone();
        let window_ms = crate::ZOOM_LEVELS[self.wf.zoom.min(crate::ZOOM_LEVELS.len() - 1)].0;
        let pos_ms = self.position * 1000.;
        let scroll = pos_ms - window_ms / 2.;
        let subs: Vec<(u64, u64)> = self.entries.iter().map(|e| (e.start_ms, e.end_ms)).collect();
        let selected = self.selected;
        let drag_ms = self.wf.sub_drag_ms;
        let accent = f.accent;
        let sep = if f.dark { rgba(1., 1., 1., 0.08) } else { rgba(0., 0., 0., 0.08) };
        let view = cx.entity().downgrade();
        canvas(
            |bounds, _, _| bounds,
            move |bounds, _, window, cx| {
                if mode == 0 {
                    return;
                }
                let w = f32::from(bounds.size.width);
                let h = f32::from(bounds.size.height);
                let o = bounds.origin;
                let rect = |x: f32, y: f32, rw: f32, rh: f32| Bounds::new(point(o.x + px(x), o.y + px(y)), size(px(rw), px(rh)));
                let to_x = move |ms: f64| ((ms - scroll) / window_ms * w as f64) as f32;

                // Mode 1: amplitude 75 % + subtitles; mode 2: amplitude 70 % + VAD 15 % + subtitles
                let (amp_h, sub_y) = if mode == 2 {
                    let a = (h * 0.70).floor();
                    (a, a + (h * 0.15).floor())
                } else {
                    let a = (h * 0.75).floor();
                    (a, a)
                };
                let sub_h = h - sub_y;
                window.paint_quad(fill(rect(0., amp_h, w, 1.), sep));
                if mode == 2 {
                    window.paint_quad(fill(rect(0., sub_y, w, 1.), sep));
                }

                let data = data.lock().unwrap();
                if let Some(data) = data.as_ref() {
                    let peaks = data.peaks_for_range(scroll, scroll + window_ms, w.max(0.) as usize);
                    let mid = amp_h / 2.;
                    let k = mid * 0.92 / data.max_peak.max(1e-6);
                    let color = rgba(0.35, 0.35, 0.45, 1.);
                    for (x, (lo, hi)) in peaks.iter().enumerate() {
                        let top = (mid - hi * k).max(0.);
                        let bot = (mid - lo * k).min(amp_h);
                        window.paint_quad(fill(rect(x as f32, top, 1., (bot - top).max(1.)), color));
                    }
                }
                drop(data);

                let vad = vad.lock().unwrap();
                let segs: &[gsubtitler_core::waveform::VadSegment] = if mode == 2 { vad.as_deref().unwrap_or(&[]) } else { &[] };
                for seg in segs {
                    if (seg.end_ms as f64) < scroll || (seg.start_ms as f64) > scroll + window_ms {
                        continue;
                    }
                    let x0 = to_x(seg.start_ms as f64).max(-1.);
                    let x1 = to_x(seg.end_ms as f64).min(w + 1.);
                    let c = if seg.confidence > 0.80 {
                        rgba(0.08, 0.25, 0.82, 0.90)
                    } else if seg.confidence > 0.55 {
                        rgba(0.18, 0.45, 0.90, 0.80)
                    } else {
                        rgba(0.35, 0.65, 1.00, 0.65)
                    };
                    window.paint_quad(fill(rect(x0, amp_h, (x1 - x0).max(2.), sub_y - amp_h), c));
                }

                // Subtitle blocks
                let font = font(crate::fluent::ui_font());
                let text = |s: String, size: f32, color: Hsla, x: f32, y: f32, window: &mut Window, cx: &mut App| {
                    let run = TextRun {
                        len: s.len(),
                        font: font.clone(),
                        color,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let line = window.text_system().shape_line(s.into(), px(size), &[run], None);
                    let _ = line.paint(point(o.x + px(x), o.y + px(y)), px(size * 1.25), TextAlign::Left, None, window, cx);
                    f32::from(line.width)
                };
                for (i, &(start, end)) in subs.iter().enumerate() {
                    let is_sel = selected == Some(i);
                    let shift = if is_sel { drag_ms } else { 0. };
                    let x0 = to_x(start as f64 + shift).max(-1.);
                    let x1 = to_x(end as f64 + shift).min(w + 1.);
                    if x1 < 0. || x0 > w {
                        continue;
                    }
                    let rw = (x1 - x0).max(2.);
                    let active = pos_ms >= start as f64 && pos_ms <= end as f64;
                    let c = if is_sel {
                        rgba(1.0, 0.60, 0.10, 0.85)
                    } else if active {
                        rgba(0.35, 0.80, 0.35, 0.85)
                    } else if !segs.is_empty() {
                        // Start vs the nearest confident speech start (negative = early)
                        match segs.iter().filter(|s| s.confidence > 0.55).min_by_key(|s| (s.start_ms as i64 - start as i64).unsigned_abs()) {
                            None => rgba(0.35, 0.60, 1.0, 0.60),
                            Some(seg) => match start as i64 - seg.start_ms as i64 {
                                -200..=150 => rgba(0.25, 0.78, 0.32, 0.85),
                                -300..=-201 | 151..=400 => rgba(0.92, 0.78, 0.18, 0.85),
                                _ => rgba(0.88, 0.28, 0.22, 0.85),
                            },
                        }
                    } else {
                        rgba(0.35, 0.60, 1.0, 0.60)
                    };
                    window.paint_quad(fill(rect(x0, sub_y, rw, sub_h), c));
                    if rw > 20. {
                        text(format!("{}", i + 1), 9., rgba(1., 1., 1., 0.85), (x0 + 3.).min(w - 4.), sub_y + (sub_h - 11.) / 2., window, cx);
                    }
                }
                drop(vad);

                // Offset of the selected block, in accent colour (+ right of the marker, − left)
                if drag_ms.abs() > 1. {
                    if let Some(&(start, _)) = selected.and_then(|i| subs.get(i)) {
                        let mx = to_x(start as f64 + drag_ms).clamp(0., w);
                        let label = offset_label(drag_ms);
                        let size = 12.;
                        // Measure, then paint at the right place
                        let width = {
                            let run = TextRun {
                                len: label.len(),
                                font: font.clone(),
                                color: accent,
                                background_color: None,
                                underline: None,
                                strikethrough: None,
                            };
                            f32::from(window.text_system().shape_line(label.clone().into(), px(size), &[run], None).width)
                        };
                        let tx = if drag_ms >= 0. { (mx + 6.).min(w - width - 2.) } else { (mx - width - 6.).max(2.) };
                        text(label, size, accent, tx, 4., window, cx);
                    }
                }

                // Playhead in the middle: orange line + triangle on top
                let orange = rgba(1.0, 0.55, 0.0, 1.0);
                let x = (w / 2.).floor();
                window.paint_quad(fill(rect(x - 0.75, 0., 1.5, h), orange));
                let mut path = PathBuilder::fill();
                path.move_to(point(o.x + px(x - 6.), o.y));
                path.line_to(point(o.x + px(x + 6.), o.y));
                path.line_to(point(o.x + px(x), o.y + px(10.)));
                path.close();
                if let Ok(p) = path.build() {
                    window.paint_path(p, orange);
                }

                // Drag the selected block (±8 px around it) → seek to its new start
                let v = view.clone();
                window.on_mouse_event(move |e: &MouseDownEvent, phase, _, cx| {
                    if !phase.bubble() || e.button != MouseButton::Left || !bounds.contains(&e.position) {
                        return;
                    }
                    let Some(&(start, end)) = selected.and_then(|i| subs.get(i)) else { return };
                    let x = f32::from(e.position.x - o.x);
                    let x0 = to_x(start as f64 + drag_ms) - 8.;
                    let x1 = to_x(end as f64 + drag_ms) + 8.;
                    if x < x0 || x > x1 {
                        return;
                    }
                    let _ = v.update(cx, |this, _| this.wf.drag = Some((x, drag_ms)));
                    cx.stop_propagation();
                });
                let v = view.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if !phase.bubble() || e.pressed_button != Some(MouseButton::Left) {
                        return;
                    }
                    let x = f32::from(e.position.x - o.x);
                    let _ = v.update(cx, |this, cx| {
                        let Some((x_press, off_press)) = this.wf.drag else { return };
                        let new_off = off_press + (x - x_press) as f64 * window_ms / w as f64;
                        this.wf.sub_drag_ms = new_off;
                        if let Some(e) = this.selected.and_then(|i| this.entries.get(i)) {
                            let target = (e.start_ms as f64 + new_off).max(0.) / 1000.;
                            this.seek_to(target, cx);
                        }
                    });
                });
                let v = view.clone();
                window.on_mouse_event(move |e: &MouseUpEvent, _, _, cx| {
                    if e.button == MouseButton::Left {
                        let _ = v.update(cx, |this, _| this.wf.drag = None);
                    }
                });
            },
        )
        .size_full()
    }
}
