//! Right column (Linux: AdwNavigationPage "Subtitles"): QC filter (under the QC badge),
//! the file bar, the subtitle list with VAD colours, sync points and QC marks, the
//! jump button and the footer. Also the QC badge (title bar) and the Edit dialog.

use crate::fluent::{Fluent, fluent, glyph, glyph_sized, icon, s};
use crate::widgets::{Tip as _, card};
use crate::{AppView, DeleteSubtitle, EditSubtitle, LIST_CONTEXT, SelectNext, SelectPrev};
use gpui_kit::component::{
    WindowExt as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputState, Textarea, TextareaState},
    scroll::ScrollableElement as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use gsubtitler_core::qc;
use gsubtitler_core::settings::SETTINGS;
use gsubtitler_core::utils::{self, SubtitleEntry};

/// QC filter rows (Linux: 3 AdwToggleGroup rows; same order as the sidebar)
const QC_FILTERS: [[(u8, &str, &str); 2]; 3] = [
    [
        (qc::FILTER_ALL, "All Errors", "Every line with any QC error"),
        (qc::FILTER_OVERLAPS, "Overlaps", "Overlaps and gaps under 80 ms"),
    ],
    [
        (qc::FILTER_CHARS, "Chars per Line", "Lines longer than the limit (Settings › Quality check)"),
        (qc::FILTER_LINES, "Line Count", "Subtitles with 3 or more lines"),
    ],
    [
        (qc::FILTER_MIN_DUR, "Min Duration", "Shorter than the minimum duration"),
        (qc::FILTER_MAX_DUR, "Max Duration", "Longer than the maximum duration"),
    ],
];

fn yellow() -> Hsla {
    rgb(0xf5c211).into()
}

/// Jump button: the list scrolls there in 300 ms, ease-out (Linux: adw::TimedAnimation)
#[derive(Clone, Copy)]
pub struct JumpAnim {
    start: std::time::Instant,
    from: f32,
    to_end: bool,
}

const JUMP_DURATION: f32 = 0.3;

impl AppView {
    /// "QC 16" (red) / "QC ✓" (green); click opens the filter (Linux header badge)
    pub fn render_qc_badge(&self, f: &Fluent, cx: &mut Context<Self>) -> AnyElement {
        if self.entries.is_empty() {
            return div().into_any_element();
        }
        let total = self.qc.total();
        let (text, fg, bg) = if total > 0 {
            (format!("QC  {}", total), f.critical, f.critical.opacity(0.14))
        } else {
            ("QC  \u{2713}".to_string(), f.success, f.success.opacity(0.14))
        };
        div()
            .id("qc-badge")
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.qc_filter_open = !this.qc_filter_open;
                // Every opening starts at "All Errors"
                if this.qc_filter_open {
                    this.qc_filter = qc::FILTER_ALL;
                }
                cx.notify();
            }))
            .min_w(s(82.))
            .h(s(34.))
            .px(s(10.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .border_1()
            .border_color(fg.opacity(0.5))
            .bg(bg)
            .text_color(fg)
            .font_weight(FontWeight::BOLD)
            .cursor_pointer()
            .tip("Quality Check — click to filter the list by error")
            .child(text)
            .into_any_element()
    }

    pub fn render_subtitle_panel(&self, f: &Fluent, width: Pixels, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(width)
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(f.chrome)
            .border_l_1()
            .border_color(f.stroke)
            .child(self.qc_reveal.render("qc-filter-reveal", || self.render_qc_filter(f, cx).into_any_element()))
            .child(self.render_file_bar(f, cx))
            .child(self.render_list(f, window, cx))
            .child(self.render_list_footer(f))
    }

    fn render_qc_filter(&self, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        let counts: Vec<(u8, usize)> = QC_FILTERS
            .iter()
            .flatten()
            .map(|(m, _, _)| (*m, if *m == qc::FILTER_ALL { self.qc.total() } else { self.qc.count(*m) }))
            .collect();
        div()
            .px(s(12.))
            .pt(s(10.))
            .pb(s(4.))
            .flex()
            .flex_col()
            .gap(s(8.))
            .child(div().font_weight(FontWeight::BOLD).child("QC Filter"))
            .children(QC_FILTERS.iter().enumerate().map(|(r, row)| {
                div()
                    .flex()
                    .p(px(2.))
                    .gap(px(2.))
                    .rounded(px(5.))
                    .border_1()
                    .border_color(f.stroke)
                    .bg(f.subtle_pressed)
                    .children(row.iter().map(|&(mode, label, tip)| {
                        let sel = self.qc_filter == mode;
                        let n = counts.iter().find(|c| c.0 == mode).map_or(0, |c| c.1);
                        div()
                            .id(SharedString::from(format!("qc-filter-{r}-{mode}")))
                            .relative()
                            .flex_1()
                            .h(s(32.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .cursor_pointer()
                            .tip(tip)
                            .text_color(if sel { f.text1 } else { f.text2 })
                            .when(sel, |d| d.bg(f.card).border_1().border_color(f.stroke))
                            .when(!sel, |d| d.hover(|st| st.bg(f.subtle_hover)))
                            .child(label)
                            .when(n > 0, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .right(s(8.))
                                        .text_size(s(11.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(f.critical)
                                        .child(n.to_string()),
                                )
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.qc_filter = mode;
                                cx.notify();
                            }))
                    }))
            }))
    }

    /// File name in a dashed frame (Linux: subtitle file bar); empty = drop area
    fn render_file_bar(&self, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.sub_path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string());
        let tip = self.sub_path.as_ref().map(|p| format!("{}\n\n{}", name.clone().unwrap_or_default(), p.display()));
        let modified = self.modified;
        div()
            .id("subtitle-file-bar")
            .mx(s(12.))
            .mt(s(12.))
            .h(s(78.))
            .flex_none()
            .rounded(px(12.))
            .border_2()
            .border_dashed()
            .border_color(f.text3.opacity(0.6))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(s(4.))
            .px(s(16.))
            .cursor_pointer()
            .hover(|d| d.bg(f.subtle_hover))
            .on_click(cx.listener(|this, _, window, cx| this.pick_subtitle(window, cx)))
            .when_some(tip, |d, t| d.tip(t))
            .map(|d| match name {
                Some(n) => d.child(
                    div()
                        .max_w_full()
                        .truncate()
                        .font_weight(FontWeight::BOLD)
                        .child(if modified { format!("{n} •") } else { n }),
                ),
                None => d
                    .child(div().font_weight(FontWeight::BOLD).child("Drop a subtitle here"))
                    .child(div().text_sm().text_color(f.text2).child("or click to open one (Ctrl+Shift+O)")),
            })
    }

    fn render_list(&self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.entries.is_empty() {
            return div()
                .flex_1()
                .min_h_0()
                .m(s(12.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(s(8.))
                .text_color(f.text2)
                .child(glyph_sized(icon::CLOSED_CAPTION, 32.).text_color(f.text3))
                .child(div().child(if self.sub_path.is_some() { "No subtitles in this file" } else { "No subtitle loaded" }))
                .into_any_element();
        }
        let view = cx.entity().downgrade();
        let f2 = f.clone();
        let list = list(self.list_state.clone(), move |ix, _window, cx| {
            let Some(this) = view.upgrade() else { return div().into_any_element() };
            let row = this.read(cx).render_row(ix, &f2, view.clone());
            let v = view.clone();
            row.on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, cx| {
                let _ = v.update(cx, |this, cx| {
                    this.list_focus.focus(window, cx);
                    if e.click_count >= 2 {
                        this.seek_to_subtitle(ix, cx);
                    } else {
                        this.select_row(ix, cx);
                    }
                });
            })
            .on_mouse_down(MouseButton::Right, {
                let v = view.clone();
                move |e: &MouseDownEvent, window, cx| {
                    let pos = e.position;
                    let _ = v.update(cx, |this, cx| {
                        this.select_row(ix, cx);
                        this.open_row_menu(ix, pos, window, cx);
                    });
                }
            })
            .into_any_element()
        })
        .size_full();
        self.step_list_jump(window);
        let scroll_top = self.list_state.logical_scroll_top().item_ix;
        let lower_half = scroll_top * 2 >= self.entries.len();
        let overflow = self.list_state.max_offset_for_scrollbar().y > px(0.);
        div()
            .flex_1()
            .min_h_0()
            .m(s(12.))
            .relative()
            .child(
                card(f)
                    .id("subtitle-list")
                    .size_full()
                    .overflow_hidden()
                    .key_context(LIST_CONTEXT)
                    .track_focus(&self.list_focus)
                    .on_action(cx.listener(|this, _: &SelectPrev, _, cx| this.move_selection(-1, cx)))
                    .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.move_selection(1, cx)))
                    .on_action(cx.listener(|this, _: &EditSubtitle, window, cx| this.edit_selected(window, cx)))
                    .on_action(cx.listener(|this, _: &DeleteSubtitle, window, cx| this.delete_selected(window, cx)))
                    .child(list)
                    .vertical_scrollbar(&self.list_state),
            )
            // Jump button: upper half → to the end, lower half → to the start
            .when(overflow, |d| {
                d.child(
                    div().absolute().right(s(14.)).bottom(s(14.)).child(
                        div()
                            .id("subtitle-jump")
                            .size(s(40.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(f.card)
                            .border_1()
                            .border_color(f.stroke)
                            .shadow_md()
                            .cursor_pointer()
                            .tip(if lower_half { "Jump to the first line" } else { "Jump to the last line" })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let from = -f32::from(this.list_state.scroll_px_offset_for_scrollbar().y);
                                this.list_jump.set(Some(JumpAnim { start: std::time::Instant::now(), from, to_end: !lower_half }));
                                cx.notify();
                            }))
                            .child(glyph(if lower_half { icon::CHEVRON_UP } else { icon::CHEVRON_DOWN }).text_color(f.accent)),
                    ),
                )
            })
            .into_any_element()
    }

    /// One frame of the jump animation; the next frame is requested until it ends
    fn step_list_jump(&self, window: &mut Window) {
        let Some(j) = self.list_jump.get() else { return };
        let t = (j.start.elapsed().as_secs_f32() / JUMP_DURATION).min(1.);
        let eased = 1. - (1. - t).powi(3);
        let target = if j.to_end { f32::from(self.list_state.max_offset_for_scrollbar().y) } else { 0. };
        let current = -f32::from(self.list_state.scroll_px_offset_for_scrollbar().y);
        let wanted = j.from + (target - j.from) * eased;
        self.list_state.scroll_by(px(wanted - current));
        if t < 1. {
            window.request_animation_frame();
        } else {
            self.list_jump.set(None);
            if j.to_end {
                self.list_state.scroll_to_end();
            } else {
                self.list_state.scroll_to(ListOffset { item_ix: 0, offset_in_item: px(0.) });
            }
        }
    }

    fn render_row(&self, ix: usize, f: &Fluent, view: WeakEntity<AppView>) -> Stateful<Div> {
        let Some(e) = self.entries.get(ix) else { return div().id(("sub-row", ix)) };
        let selected = self.selected == Some(ix);
        let point = self.sync_points.iter().find(|p| p.subtitle_index == ix).cloned();
        let flagged = ix < self.qc.len() && self.qc.flagged(ix, self.qc_filter);
        let show_colors = self.sync_mode != 0 && SETTINGS.lock().map(|s| s.show_subtitle_colors).unwrap_or(true);
        let vad = show_colors.then(|| self.vad_scores.get(ix).copied()).flatten();
        let indicator = match vad {
            Some(1) => f.success,
            Some(2) => yellow(),
            Some(3) => f.critical,
            Some(4) => f.text3.opacity(0.35),
            _ => transparent_black(),
        };
        let text_color = if flagged { f.critical } else { f.text1 };
        let bg = if selected && flagged {
            f.critical.opacity(0.20)
        } else if selected {
            f.attention_bg
        } else {
            transparent_black()
        };
        let duration = e.end_ms.saturating_sub(e.start_ms);
        let time = format!(
            "{} → {}  ({})",
            utils::format_srt_time(e.start_ms),
            utils::format_srt_time(e.end_ms),
            utils::format_duration_short(duration)
        );
        let show_add = point.is_none() && self.double_clicked == Some(ix);
        div()
            .id(("sub-row", ix))
            .w_full()
            .border_b_1()
            .border_color(f.divider)
            .child(
                div()
                    .relative()
                    .px(s(12.))
                    .py(s(8.))
                    .flex()
                    .items_center()
                    .gap(s(12.))
                    .bg(bg)
                    .when(!selected, |d| d.hover(|d| d.bg(f.subtle_hover)))
                    .when(point.is_some(), |d| d.m(px(3.)).rounded(px(8.)).border_3().border_color(f.accent))
                    .child(div().w(px(4.)).h(s(36.)).flex_none().rounded(px(2.)).bg(indicator))
                    .child(
                        div()
                            .w(s(34.))
                            .flex_none()
                            .flex()
                            .justify_end()
                            .text_sm()
                            .text_color(f.text2)
                            .font_family(crate::fluent::mono_font())
                            .child(e.index.to_string()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().text_color(text_color).child(utils::strip_html_tags(&e.text)))
                            .child(div().text_color(if flagged { f.critical.opacity(0.8) } else { f.text2 }).child(time))
                            .when_some(point.clone(), |d, p| {
                                d.child(
                                    div()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(f.accent)
                                        .child(format!("{} → {}", utils::format_srt_time(p.original_ms), utils::format_srt_time(p.target_ms))),
                                )
                            }),
                    )
                    .when(point.is_some(), |d| d.child(row_button(ix, false, f, view.clone())))
                    .when(show_add, |d| d.child(row_button(ix, true, f, view.clone()))),
            )
    }

    fn render_list_footer(&self, f: &Fluent) -> impl IntoElement {
        let n = self.entries.len();
        let points = self.sync_points.len();
        div()
            .h(s(38.))
            .px(s(18.))
            .flex()
            .items_center()
            .text_sm()
            .text_color(f.text2)
            .child(div().flex_1().child(if self.sub_path.is_some() {
                format!("{} subtitle{}", n, if n == 1 { "" } else { "s" })
            } else {
                String::new()
            }))
            .child(div().flex_1().flex().justify_center().text_color(f.accent).child(if points > 0 {
                format!("{} sync pt{}", points, if points == 1 { "" } else { "s" })
            } else {
                String::new()
            }))
            .child(
                div()
                    .id("subtitle-format")
                    .flex_1()
                    .flex()
                    .justify_end()
                    .gap(s(14.))
                    .font_family(crate::fluent::mono_font())
                    .when(self.sub_path.is_some(), |d| {
                        d.tip(self.encoding_tooltip.clone())
                            .child(gsubtitler_core::subfile::line_ending_label(&self.line_ending))
                            .child(gsubtitler_core::catalog::encoding_short_label(&self.encoding))
                    }),
            )
    }

    /// Right click on a line (Linux: Set to Video | Edit | Delete)
    fn open_row_menu(&mut self, ix: usize, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        self.open_ctx_menu(
            position,
            move |menu, _, _| {
                let (v1, v2, v3) = (view.clone(), view.clone(), view.clone());
                menu.min_w(px(200.))
                    .item(crate::widgets::menu_row(Some(icon::PLAY), "Set to Video", None).on_click(move |_, _, cx| {
                        let _ = v1.update(cx, |this, cx| this.seek_to_subtitle(ix, cx));
                    }))
                    .separator()
                    .item(crate::widgets::menu_row(Some(icon::EDIT), "Edit", Some("F2")).on_click(move |_, window, cx| {
                        let _ = v2.update(cx, |this, cx| this.edit_selected(window, cx));
                    }))
                    .separator()
                    .item(crate::widgets::menu_row(Some(icon::DELETE), "Delete", Some("Del")).on_click(move |_, window, cx| {
                        let _ = v3.update(cx, |this, cx| this.delete_selected(window, cx));
                    }))
            },
            window,
            cx,
        );
    }
}

/// [+] add / [−] remove sync point (round, flat)
fn row_button(ix: usize, add: bool, f: &Fluent, view: WeakEntity<AppView>) -> impl IntoElement {
    div()
        .id(("sync-btn", ix))
        .size(s(32.))
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|d| d.bg(f.subtle_hover))
        .tip(if add { "Add sync point (line starts at the current video position)" } else { "Remove sync point" })
        .child(glyph(if add { icon::ADD } else { icon::REMOVE }).text_color(f.accent))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| {
            let _ = view.update(cx, |this, cx| {
                if add {
                    this.add_sync_point(ix, window, cx);
                } else {
                    this.remove_sync_point(ix, cx);
                }
            });
        })
}

/// Edit Subtitle #N (Linux: adw::Dialog with text and Start / End / Duration)
pub fn open_edit_dialog(view: WeakEntity<AppView>, idx: usize, entry: SubtitleEntry, window: &mut Window, cx: &mut App) {
    let text = cx.new(|cx| TextareaState::new(window, cx).rows(4).default_value(utils::strip_html_tags(&entry.text)));
    let start = cx.new(|cx| InputState::new(window, cx).default_value(utils::format_srt_time(entry.start_ms)));
    let end = cx.new(|cx| InputState::new(window, cx).default_value(utils::format_srt_time(entry.end_ms)));
    let dur_ms = entry.end_ms.saturating_sub(entry.start_ms);
    let duration = cx.new(|cx| InputState::new(window, cx).default_value(utils::format_srt_time(dur_ms)));
    let focus_text = text.clone();
    window.defer(cx, move |window, cx| focus_text.update(cx, |t, cx| t.focus(window, cx)));
    let original_text = entry.text.clone();
    window.open_dialog(cx, move |dialog, _, cx| {
        let f = fluent(cx).clone();
        let field = |label: &'static str, state: &Entity<InputState>| {
            div()
                .flex()
                .items_center()
                .gap(s(12.))
                .child(div().w(s(80.)).text_color(f.text2).child(label))
                .child(div().flex_1().font_family(crate::fluent::mono_font()).child(Input::new(state)))
        };
        let (text2, start2, end2, duration2) = (text.clone(), start.clone(), end.clone(), duration.clone());
        let view = view.clone();
        let original_text = original_text.clone();
        let entry = entry.clone();
        let apply = move |window: &mut Window, cx: &mut App| {
            let parse = |s: &Entity<InputState>, cx: &App| utils::parse_srt_time(s.read(cx).value().trim());
            let (Some(st), Some(en), Some(du)) = (parse(&start2, cx), parse(&end2, cx), parse(&duration2, cx)) else {
                crate::widgets::notify(gpui_kit::component::notification::Notification::error("Times must look like 00:01:02,345"), true, window, cx);
                return false;
            };
            // Duration edited (end left as it was) → end follows the duration
            let en = if du != dur_ms && en == entry.end_ms { st + du } else { en };
            if en <= st {
                crate::widgets::notify(gpui_kit::component::notification::Notification::error("End must be after Start"), true, window, cx);
                return false;
            }
            let new_text = text2.read(cx).value().to_string();
            // Unchanged visible text keeps its tags (<i> …)
            let new_text = if new_text == utils::strip_html_tags(&original_text) { original_text.clone() } else { new_text };
            let _ = view.update(cx, |this, cx| this.apply_edit(idx, new_text, st, en, window, cx));
            true
        };
        dialog
            .bg(f.card)
            .w(px(480.))
            .title(format!("Edit Subtitle #{}", entry.index))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(s(16.))
                    .child(div().font_weight(FontWeight::BOLD).child("Text"))
                    .child(Textarea::new(&text).h(s(110.)))
                    .child(div().font_weight(FontWeight::BOLD).child("Timing"))
                    .child(field("Start", &start))
                    .child(field("End", &end))
                    .child(field("Duration", &duration)),
            )
            .footer(
                div()
                    .w_full()
                    .flex()
                    .gap_2()
                    .child(Button::new("edit-cancel").label("Cancel").flex_1().on_click(|_, window, cx| window.close_dialog(cx)))
                    .child(Button::new("edit-apply").label("Apply").primary().flex_1().on_click({
                        let apply = apply.clone();
                        move |_, window, cx| {
                            if apply(window, cx) {
                                window.close_dialog(cx);
                            }
                        }
                    })),
            )
    });
}
