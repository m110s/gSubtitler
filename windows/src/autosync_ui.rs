//! Auto sync (Linux: auto_find_offset / show_auto_sync_results / apply_auto_offset):
//! Find runs offset, FPS and piecewise in the background, picks the recommended
//! option (`autosync::choose`), Apply applies the selected one. A piecewise result
//! that leaves lines out (scenes the video does not have) asks first.

use crate::AppView;
use crate::fluent::{fluent, s};
use gpui_kit::component::{WindowExt as _, button::{Button, ButtonVariants as _}};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use gsubtitler_core::autosync::{self, Choice};
use gsubtitler_core::utils::{self, PiecewiseResult};
use gsubtitler_core::app_log;
use std::rc::Rc;

pub const MATCH_TIP: &str = "% match: share of subtitles after a pause (≥ 2 s) that start within \
    0.5 s of detected speech. Only a guide for comparing the options: music, effects and \
    quiet lines hide speech from the analysis, so a well-fitting subtitle can still show a \
    low percentage. The recommended option is chosen from the overall fit, not only from it.";

pub fn fmt_secs(ms: i64) -> String {
    format!("{}{:.1}s", if ms >= 0 { "+" } else { "" }, ms as f64 / 1000.0)
}

fn pct(r: f64) -> u32 {
    (r * 100.0).round() as u32
}

/// Text of the three auto sync rows: (title, subtitle, value, tooltip)
pub fn rows(app: &AppView) -> [(&'static str, String, String, Option<String>); 3] {
    let a = &app.auto;
    let offset = match &a.offset {
        Some(o) => (format!("Single time shift\n{}% match", pct(o.match_ratio)), fmt_secs(o.offset_ms), Some(MATCH_TIP.to_string())),
        None if a.searching => ("Searching…\n ".to_string(), String::new(), None),
        None => ("Click Find to detect offset".to_string(), String::new(), None),
    };
    let fps = match &a.fps {
        Some(f) => (format!("{}\n{}% match", f.fps_label, pct(f.match_ratio)), fmt_secs(f.offset_ms), Some(MATCH_TIP.to_string())),
        None => ("FPS detection (23.976↔25)".to_string(), String::new(), None),
    };
    let piecewise = match (&a.piecewise, a.offset.is_some()) {
        (Some(r), _) => {
            let first = r.segments.first().map_or(0, |s| s.offset_ms);
            let last = r.segments.last().map_or(0, |s| s.offset_ms);
            let scale_note = r
                .segments
                .first()
                .filter(|s| !s.fps_label.is_empty())
                .map_or(String::new(), |s| format!(", {}", s.fps_label));
            let left_out: usize = r.dropped.iter().map(|d| d.1 - d.0).sum();
            let plural = |n: usize| if n == 1 { "" } else { "s" };
            let note = if left_out > 0 { format!(" · {left_out} line{} don’t fit", plural(left_out)) } else { String::new() };
            let tip = if left_out > 0 {
                format!(
                    "{left_out} line{} from {} scene{} have no place in this video (scenes cut from a longer \
                     version, or out of order). Apply lists them and asks whether to remove them.\n\n{MATCH_TIP}",
                    plural(left_out),
                    r.dropped.len(),
                    plural(r.dropped.len())
                )
            } else {
                MATCH_TIP.to_string()
            };
            (
                format!("{} → {}{}\n{}% match{}", fmt_secs(first), fmt_secs(last), scale_note, pct(r.match_ratio), note),
                format!("{} parts", r.segments.len()),
                Some(tip),
            )
        }
        (None, true) => ("No time jumps found\n ".to_string(), String::new(), None),
        (None, false) => ("Different shift per part (e.g. ad breaks)".to_string(), String::new(), None),
    };
    [
        ("Offset only", offset.0, offset.1, offset.2),
        ("Offset + FPS", fps.0, fps.1, fps.2),
        ("Piecewise", piecewise.0, piecewise.1, piecewise.2),
    ]
}

impl AppView {
    /// New subtitle / Apply / new analysis: results no longer apply
    pub fn reset_auto_sync(&mut self) {
        let generation = self.auto.generation + 1;
        self.auto = crate::AutoSync { generation, ..Default::default() };
    }

    /// Apply is possible when the selected option has a result
    pub fn auto_apply_enabled(&self) -> bool {
        match self.auto.choice {
            2 => self.auto.piecewise.is_some(),
            1 => self.auto.fps.is_some(),
            _ => self.auto.offset.is_some(),
        }
    }

    pub fn auto_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let subs: Vec<(u64, u64)> = self.entries.iter().map(|e| (e.start_ms, e.end_ms)).collect();
        if subs.is_empty() {
            self.toast("No subtitles loaded", window, cx);
            return;
        }
        let Some(vad) = self.wf.vad.lock().unwrap().clone() else {
            self.toast("Run audio analysis first", window, cx);
            return;
        };
        self.reset_auto_sync();
        let generation = self.auto.generation;
        self.auto.searching = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let t = std::time::Instant::now();
                    let sp = autosync::SpeechMap::new(&vad)?;
                    let offset = autosync::find_offset(&subs, &sp)?;
                    let fps = autosync::find_fps(&subs, &sp);
                    let piecewise = autosync::find_piecewise(&subs, &sp, &offset, fps.as_ref());
                    app_log!("[auto-sync] search took {:.2}s", t.elapsed().as_secs_f64());
                    Some((offset, fps, piecewise))
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.auto.generation != generation {
                    return;
                }
                this.auto.searching = false;
                match result {
                    Some((offset, fps, piecewise)) => {
                        let choice = autosync::choose(&offset, fps.as_ref(), piecewise.as_ref());
                        app_log!(
                            "[auto-sync] offset: {}ms, score {:.0}, match {:.1}%",
                            offset.offset_ms, offset.score, offset.match_ratio * 100.0
                        );
                        if let Some(f) = &fps {
                            app_log!(
                                "[auto-sync] fps {}: offset={}ms, scale={:.5}, score {:.0}, match {:.1}%",
                                f.fps_label, f.offset_ms, f.scale, f.score, f.match_ratio * 100.0
                            );
                        }
                        if let Some(pw) = &piecewise {
                            let r = &pw.result;
                            app_log!(
                                "[auto-sync] piecewise: {} segments, gain {:.0}%, match {:.1}%, dropped {:?}",
                                r.segments.len(), (pw.gain - 1.0) * 100.0, r.match_ratio * 100.0, r.dropped
                            );
                        }
                        this.auto.choice = match choice {
                            Choice::Piecewise => 2,
                            Choice::Fps => 1,
                            Choice::Offset => 0,
                        };
                        this.auto.offset = Some(offset);
                        this.auto.fps = fps;
                        this.auto.piecewise = piecewise.map(|p| p.result);
                    }
                    None => this.toast("Could not find offset — not enough speech or subtitles", window, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn auto_apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.auto.choice {
            2 => {
                let Some(pw) = self.auto.piecewise.clone() else { return };
                if pw.dropped.is_empty() {
                    self.apply_piecewise_now(&pw, false, window, cx);
                } else {
                    confirm_left_out_lines(cx.entity().downgrade(), pw, &self.entries, window, cx);
                }
            }
            1 => {
                let Some(f) = self.auto.fps.clone() else { return };
                utils::apply_linear_sync(&mut self.entries, f.offset_ms, f.scale);
                let msg = format!(
                    "FPS sync applied: {} {}{:.1}s → {} subtitles",
                    f.fps_label,
                    if f.offset_ms >= 0 { "+" } else { "" },
                    f.offset_ms as f64 / 1000.,
                    self.entries.len()
                );
                self.finish_auto_apply(msg, false, window, cx);
            }
            _ => {
                let Some(o) = self.auto.offset.clone() else { return };
                let msg = if o.offset_ms == 0 {
                    "Offset is 0 — subtitles already aligned".to_string()
                } else {
                    utils::apply_global_offset(&mut self.entries, o.offset_ms);
                    format!(
                        "Offset sync applied: {}{:.1}s → {} subtitles",
                        if o.offset_ms >= 0 { "+" } else { "" },
                        o.offset_ms as f64 / 1000.,
                        self.entries.len()
                    )
                };
                self.finish_auto_apply(msg, false, window, cx);
            }
        }
    }

    pub fn apply_piecewise_now(&mut self, pw: &PiecewiseResult, remove: bool, window: &mut Window, cx: &mut Context<Self>) {
        if remove {
            for &(a, b) in &pw.dropped {
                for e in self.entries.iter().take(b).skip(a) {
                    app_log!("[auto-sync] removed #{} {}: {}", e.index, utils::format_srt_time(e.start_ms), e.text.replace('\n', " | "));
                }
            }
        }
        let removed = autosync::apply_piecewise(&mut self.entries, pw, remove, utils::MIN_GAP_MS);
        let n = self.entries.len();
        let msg = if removed > 0 {
            format!(
                "Piecewise sync applied: {} parts, {} line{} removed → {} subtitles",
                pw.segments.len(),
                removed,
                if removed == 1 { "" } else { "s" },
                n
            )
        } else {
            format!("Piecewise sync applied: {} segments → {} subtitles", pw.segments.len(), n)
        };
        self.finish_auto_apply(msg, removed > 0, window, cx);
    }

    fn finish_auto_apply(&mut self, msg: String, count_changed: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.wf.sub_drag_ms = 0.;
        self.sync_points.clear();
        self.double_clicked = None;
        self.reset_auto_sync();
        self.entries_changed(count_changed, window, cx);
        self.toast(msg, window, cx);
    }
}

fn clock(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) }
}

/// One cut scene in the dialog
struct Scene {
    title: String,
    subtitle: String,
    lines: Vec<(String, String)>,
}

/// "Some Lines Don’t Fit This Video": scenes with their lines → Cancel / Keep / Remove
fn confirm_left_out_lines(
    view: WeakEntity<AppView>,
    pw: PiecewiseResult,
    entries: &[gsubtitler_core::utils::SubtitleEntry],
    window: &mut Window,
    cx: &mut App,
) {
    let one_line = |t: &str| utils::strip_html_tags(t).replace('\n', " / ").trim().to_string();
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    let lines: usize = pw.dropped.iter().map(|d| d.1 - d.0).sum();
    let scenes: Vec<Scene> = pw
        .dropped
        .iter()
        .filter_map(|&(a, b)| {
            let b = b.min(entries.len());
            if a >= b {
                return None;
            }
            let cut_at = a.checked_sub(1).and_then(|p| {
                let seg = pw.segments.iter().find(|s| p >= s.sub_start_idx && p < s.sub_end_idx)?;
                Some(((entries[p].end_ms as f64 * seg.scale) as i64 + seg.offset_ms).max(0) as u64)
            });
            let first = one_line(&entries[a].text);
            Some(Scene {
                title: format!("{} – {} · {} line{}", clock(entries[a].start_ms), clock(entries[b - 1].end_ms), b - a, plural(b - a)),
                subtitle: match cut_at {
                    Some(t) => format!("Cut at {} in the video · “{}”", clock(t), first),
                    None => format!("“{}”", first),
                },
                lines: entries[a..b].iter().map(|e| (clock(e.start_ms), one_line(&e.text))).collect(),
            })
        })
        .collect();
    let body = format!(
        "{lines} line{} from {} scene{} have no place in this video: the lines around them leave \
         no room. Usually the subtitle is made for a longer version (an extended cut or another \
         release) and these scenes were cut, or its scenes are out of order.\n\nTimes below are \
         from the subtitle. Kept lines overlap the following lines (Quality Check marks them).",
        plural(lines),
        scenes.len(),
        plural(scenes.len())
    );
    let scenes = Rc::new(scenes);
    let expanded = Rc::new(std::cell::RefCell::new(std::collections::HashSet::<usize>::new()));
    let pw = Rc::new(pw);
    window.open_alert_dialog(cx, move |alert, _, cx| {
        let f = fluent(cx).clone();
        let (keep_view, keep_pw) = (view.clone(), pw.clone());
        let (rm_view, rm_pw) = (view.clone(), pw.clone());
        let expanded = expanded.clone();
        let list = div()
            .id("left-out-scenes")
            .max_h(s(360.))
            .overflow_y_scroll()
            .rounded(px(8.))
            .border_1()
            .border_color(f.stroke)
            .children(scenes.iter().enumerate().map(|(i, sc)| {
                let open = expanded.borrow().contains(&i);
                let toggle = expanded.clone();
                div()
                    .when(i > 0, |d| d.border_t_1().border_color(f.divider))
                    .child(
                        div()
                            .id(("scene", i))
                            .px(s(12.))
                            .py(s(8.))
                            .flex()
                            .items_center()
                            .gap(s(8.))
                            .cursor_pointer()
                            .hover(|d| d.bg(f.subtle_hover))
                            .on_click(move |_, window, _| {
                                let mut set = toggle.borrow_mut();
                                if !set.remove(&i) {
                                    set.insert(i);
                                }
                                window.refresh();
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().child(sc.title.clone()))
                                    .child(div().text_xs().text_color(f.text2).truncate().child(sc.subtitle.clone())),
                            )
                            .child(crate::fluent::glyph_sized(
                                if open { crate::fluent::icon::CHEVRON_UP } else { crate::fluent::icon::CHEVRON_DOWN },
                                10.,
                            )),
                    )
                    .when(open, |d| {
                        d.children(sc.lines.iter().map(|(t, text)| {
                            div()
                                .px(s(12.))
                                .py(s(6.))
                                .border_t_1()
                                .border_color(f.divider)
                                .flex()
                                .gap(s(12.))
                                .child(div().flex_none().text_color(f.text2).font_family(crate::fluent::mono_font()).child(t.clone()))
                                .child(div().flex_1().min_w_0().child(text.clone()))
                        }))
                    })
            }));
        let footer = div()
            .w_full()
            .flex()
            .justify_end()
            .gap_2()
            .child(Button::new("left-out-cancel").label("Cancel").min_w(px(96.)).on_click(|_, window, cx| window.close_dialog(cx)))
            .child(Button::new("left-out-keep").label("Keep Lines").min_w(px(96.)).on_click(move |_, window, cx| {
                window.close_dialog(cx);
                let pw = keep_pw.clone();
                let _ = keep_view.update(cx, |this, cx| this.apply_piecewise_now(&pw, false, window, cx));
            }))
            .child(
                Button::new("left-out-remove").label("Remove Lines").primary().min_w(px(96.)).on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    let pw = rm_pw.clone();
                    let _ = rm_view.update(cx, |this, cx| this.apply_piecewise_now(&pw, true, window, cx));
                }),
            );
        alert
            .bg(f.card)
            .width(px(620.))
            .title("Some Lines Don’t Fit This Video")
            .description(body.clone())
            .child(div().pt_2().child(list))
            .footer(footer)
    });
}
