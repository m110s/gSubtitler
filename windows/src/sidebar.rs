//! Left sidebar (Linux: AdwToolbarView #sidebar_toolbar): tabs Sync / Subs / QC,
//! Save Subtitle (or Download & Load on Subs) at the bottom, footer with the count,
//! the search languages and the length.

use crate::fluent::{Fluent, glyph, icon, s};
use crate::subs::QcFix;
use crate::widgets::{ActionKind, Tip as _, action_button, card, menu_item, sidebar_tabs};
use crate::{Analysis, AppView, SIDEBAR_WIDTH, ZOOM_LEVELS};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    radio::Radio,
    scroll::ScrollableElement as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use gpui_kit::component::Disableable as _;
use gsubtitler_core::catalog;
use gsubtitler_core::settings::SETTINGS;

const TABS: [(char, &str); 3] = [(icon::SYNC, "Sync"), (icon::CLOSED_CAPTION, "Subs"), (icon::CHECK_MARK, "QC")];

const TIP_ENCODING: &str = "Character encoding used to read and write subtitle files. Change if text appears garbled.";
const TIP_SYNC_MODE: &str = "Choose how subtitles are synchronized. Simple uses manual sync points. Waveform adds audio \
    visualization. VAD uses voice activity detection for automatic alignment.";
const TIP_AUTO_SYNC: &str = "Automatically detect and fix subtitle timing offset using VAD analysis. Offset corrects a \
    constant time shift. Offset + FPS also fixes framerate mismatch (e.g. 23.976 → 25). Piecewise handles multiple time \
    shifts within a file.";
const TIP_ZOOM: &str = "Controls the visible time range in the waveform view. Zoom in to see fine detail, zoom out for a \
    broader overview.";

const SYNC_MODES: [(&str, &str); 3] = [
    ("Simple Sync", "Sync points only"),
    ("Sync + Waveform", "Waveform with subtitles"),
    ("Waveform + VAD Silero", "Waveform with VAD segments"),
];

/// Bold section heading with a tooltip (Linux: .heading labels)
fn heading(id: &'static str, text: &'static str, tip: &'static str) -> impl IntoElement {
    div().id(id).pt(s(8.)).pb(s(8.)).font_weight(FontWeight::BOLD).tip(tip).child(text)
}

/// Page of a sidebar tab: scrolls when the window is too low. The scrolling element is
/// not the flex column itself: there the cards would shrink and cut off their rows
/// instead of making the page longer.
fn scroll_page(id: &'static str, scroll: &ScrollHandle, page: Div) -> impl IntoElement {
    div()
        .relative()
        .size_full()
        .child(div().id(id).size_full().overflow_y_scroll().track_scroll(scroll).child(page.p(s(12.))))
        .vertical_scrollbar(scroll)
}

impl AppView {
    pub fn render_sidebar(&self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity().downgrade();
        let content = match self.sidebar_tab {
            0 => self.render_sync_tab(f, window, cx).into_any_element(),
            1 => self.render_search_tab(f, window, cx),
            _ => self.render_qc_tab(f, cx).into_any_element(),
        };
        let qc_dot = self.qc.total() > 0;
        div()
            .w(s(SIDEBAR_WIDTH))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(f.chrome)
            .border_r_1()
            .border_color(f.stroke)
            .child(
                div()
                    .relative()
                    .child(sidebar_tabs("sidebar-tabs", f, &TABS, self.sidebar_tab, move |ix, _, cx| {
                        let _ = view.update(cx, |this, cx| {
                            this.sidebar_tab = ix;
                            cx.notify();
                        });
                    }))
                    // Red dot on the QC tab while there are issues
                    .when(qc_dot, |d| {
                        d.child(div().absolute().top(s(10.)).right(s(26.)).size(px(8.)).rounded_full().bg(f.critical))
                    }),
            )
            .child(div().flex_1().min_h_0().child(content))
            .child(self.render_sidebar_bottom(f, cx))
            .child(self.render_sidebar_footer(f))
    }

    fn render_sidebar_bottom(&self, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        let button = if self.sidebar_tab == 1 {
            let enabled = self.search_can_download();
            action_button("download-load", f, ActionKind::Suggested, "Download & Load", !enabled)
                .w_full()
                .when(enabled, |d| d.on_click(cx.listener(|this, _, window, cx| this.search_download(window, cx))))
        } else {
            let enabled = self.sub_path.is_some() && self.modified;
            action_button("save-subtitle", f, ActionKind::Suggested, "Save Subtitle", !enabled)
                .w_full()
                .tip("Save (Ctrl+S)")
                .when(enabled, |d| d.on_click(cx.listener(|this, _, window, cx| this.save(window, cx))))
        };
        div().px(s(12.)).pt(s(8.)).pb(s(4.)).child(button)
    }

    fn render_sidebar_footer(&self, f: &Fluent) -> impl IntoElement {
        let langs = SETTINGS.lock().map(|s| s.languages.clone()).unwrap_or_default();
        let short = langs.iter().map(|t| t.to_uppercase()).collect::<Vec<_>>().join(", ");
        let names = langs.iter().map(|t| catalog::language_name(t)).collect::<Vec<_>>().join(", ");
        let n = self.entries.len();
        div()
            .h(s(38.))
            .px(s(18.))
            .flex()
            .items_center()
            .gap(s(12.))
            .text_sm()
            .text_color(f.text2)
            .child(div().flex_1().child(if n == 0 {
                "No data.".to_string()
            } else {
                format!("{} subtitle{}", n, if n == 1 { "" } else { "s" })
            }))
            .child(div().id("sidebar-languages").tip(format!("Search languages: {}", names)).child(short))
            .when(n > 0, |d| d.child(gsubtitler_core::subfile::total_duration_label(&self.entries)))
    }

    // ── Sync tab ───────────────────────────────────────────────────────────

    fn render_sync_tab(&self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div()
            .flex()
            .flex_col()
            .child(heading("h-encoding", "Subtitle encoding", TIP_ENCODING))
            .child(card(f).child(self.render_encoding_row(f, window, cx)))
            .child(div().h(s(12.)))
            .child(heading("h-sync-mode", "Sync mode", TIP_SYNC_MODE))
            .child(self.render_sync_modes(f, cx))
            .child(div().h(s(12.)))
            .child(heading("h-auto-sync", "Auto sync", TIP_AUTO_SYNC))
            .child(self.render_auto_sync(f, cx))
            .child(div().h(s(12.)))
            .child(heading("h-zoom", "Waveform zoom", TIP_ZOOM))
            .child(self.render_zoom(f, cx));
        scroll_page("sync-tab", &self.sidebar_scroll[0], page)
    }

    /// Encoding ▾ (Linux: AdwComboRow over the encodings from Preferences; a detected
    /// one that is not in the list is shown too)
    fn render_encoding_row(&self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut ids = SETTINGS.lock().map(|s| s.subtitle_encodings.clone()).unwrap_or_default();
        if !ids.iter().any(|i| *i == self.encoding) {
            ids.push(self.encoding.clone());
        }
        let current = self.encoding.clone();
        let loaded = self.sub_path.is_some();
        let view = cx.entity().downgrade();
        let trigger = Button::new("encoding")
            .ghost()
            .disabled(!loaded)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(s(8.))
                    .child(catalog::encoding_short_label(&current))
                    .child(crate::fluent::glyph_sized(icon::CHEVRON_DOWN, 10.)),
            );
        let menu = crate::widgets::shadow_dropdown("encoding-popup", Anchor::TopRight, trigger, f, window, cx, move |mut menu, _, _| {
            menu = menu.min_w(px(220.));
            for id in &ids {
                let v = view.clone();
                let enc = id.clone();
                menu = menu.item(menu_item(catalog::encoding_label(id)).checked(*id == current).on_click(move |_, window, cx| {
                    let enc = enc.clone();
                    let _ = v.update(cx, |this, cx| this.reload_with_encoding(&enc, window, cx));
                }));
            }
            menu
        });
        div()
            .id("encoding-row")
            .h(s(56.))
            .pl(s(14.))
            .pr(s(8.))
            .flex()
            .items_center()
            .when(!self.encoding_tooltip.is_empty(), |d| d.tip(self.encoding_tooltip.clone()))
            .child(div().flex_1().child("Encoding"))
            .child(menu)
    }

    fn render_sync_modes(&self, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        let count = SYNC_MODES.len();
        card(f).overflow_hidden().children(SYNC_MODES.iter().enumerate().map(|(i, (title, sub))| {
            let mode = i as u8;
            let on = self.sync_mode == mode;
            div()
                .id(("sync-mode", i))
                .px(s(14.))
                .py(s(9.))
                .flex()
                .items_center()
                .cursor_pointer()
                .hover(|d| d.bg(f.subtle_hover))
                .when(i + 1 < count, |d| d.border_b_1().border_color(f.divider))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.sync_mode = mode;
                    cx.notify();
                }))
                .child(
                    div()
                        .flex_1()
                        .child(div().child(*title))
                        .child(div().text_xs().text_color(f.text2).child(*sub)),
                )
                .child(Radio::new(("sync-mode-radio", i)).checked(on).on_click(cx.listener(move |this, _, _, cx| {
                    this.sync_mode = mode;
                    cx.notify();
                })))
        }))
    }

    fn render_auto_sync(&self, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = self.analysis == Analysis::Done && !self.entries.is_empty();
        let rows = crate::autosync_ui::rows(self);
        let searching = self.auto.searching;
        card(f)
            .overflow_hidden()
            .when(!ready, |d| d.opacity(0.55))
            .children(rows.into_iter().enumerate().map(|(i, (title, sub, value, tip))| {
                let on = self.auto.choice == i;
                div()
                    .id(("auto-sync", i))
                    .px(s(14.))
                    .py(s(9.))
                    .min_h(s(66.))
                    .flex()
                    .items_center()
                    .gap(s(8.))
                    .border_b_1()
                    .border_color(f.divider)
                    .when_some(tip, |d, t| d.tip(t))
                    .when(ready, |d| {
                        d.cursor_pointer().hover(|d| d.bg(f.subtle_hover)).on_click(cx.listener(move |this, _, _, cx| {
                            this.auto.choice = i;
                            cx.notify();
                        }))
                    })
                    .child({
                        // Always title + exactly two description lines, each on one line:
                        // the row keeps its height before Find, while searching and with results
                        let mut lines: Vec<String> = sub.lines().take(2).map(str::to_string).collect();
                        lines.resize(2, String::new());
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(title))
                            .children(lines.into_iter().map(|l| {
                                div()
                                    .h(s(16.))
                                    .truncate()
                                    .text_xs()
                                    .text_color(f.text2)
                                    .child(if l.trim().is_empty() { " ".to_string() } else { l })
                            }))
                    })
                    .when(!value.is_empty(), |d| d.child(div().text_color(f.accent).font_weight(FontWeight::BOLD).child(value)))
                    .child(Radio::new(("auto-sync-radio", i)).checked(on).disabled(!ready).on_click(cx.listener(move |this, _, _, cx| {
                        this.auto.choice = i;
                        cx.notify();
                    })))
            }))
            .child(
                div()
                    .p(s(10.))
                    .flex()
                    .gap(s(8.))
                    .child(
                        Button::new("auto-find")
                            .label(if searching { "Finding…" } else { "Find" })
                            .flex_1()
                            .disabled(!ready || searching)
                            .on_click(cx.listener(|this, _, window, cx| this.auto_find(window, cx))),
                    )
                    .child(
                        Button::new("auto-apply")
                            .label("Apply")
                            .primary()
                            .flex_1()
                            .disabled(!ready || !self.auto_apply_enabled())
                            .on_click(cx.listener(|this, _, window, cx| this.auto_apply(window, cx))),
                    ),
            )
    }

    /// 8 steps with marks and labels (Linux: GtkScale with marks)
    fn render_zoom(&self, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        let n = ZOOM_LEVELS.len();
        let sel = self.wf.zoom.min(n - 1);
        div()
            .px(s(10.))
            .pt(s(4.))
            .flex()
            .flex_col()
            .gap(s(4.))
            .child(
                div()
                    .relative()
                    .h(s(24.))
                    .flex()
                    .items_center()
                    .child(div().absolute().left(s(6.)).right(s(6.)).h(px(4.)).rounded(px(2.)).bg(f.text3.opacity(0.4)))
                    .child(
                        div()
                            .absolute()
                            .left(s(6.))
                            .w(relative(sel as f32 / (n - 1) as f32 * 0.96))
                            .h(px(4.))
                            .rounded(px(2.))
                            .bg(f.accent),
                    )
                    .child(div().size_full().flex().justify_between().children((0..n).map(|i| {
                        let on = i == sel;
                        div()
                            .id(("zoom", i))
                            .size(s(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.wf.zoom = i;
                                cx.notify();
                            }))
                            .child(if on {
                                div()
                                    .size(s(18.))
                                    .rounded_full()
                                    .bg(f.card)
                                    .border_1()
                                    .border_color(f.stroke)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(div().size(s(10.)).rounded_full().bg(f.accent))
                            } else {
                                div().size(px(6.)).rounded_full().bg(f.text3)
                            })
                    }))),
            )
            .child(div().flex().justify_between().text_sm().text_color(f.text2).children(ZOOM_LEVELS.iter().map(|(_, l)| div().w(s(28.)).flex().justify_center().child(*l))))
    }

    // ── QC tab ─────────────────────────────────────────────────────────────

    fn render_qc_tab(&self, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        let (max_chars, min_ms, max_ms) = SETTINGS
            .lock()
            .map(|s| (s.max_chars_per_line as usize, s.min_subtitle_duration_ms, s.max_subtitle_duration_ms))
            .unwrap_or((42, 1000, 6000));
        let threshold = if self.char_fix_applied { max_chars + 3 } else { max_chars };
        let loaded = !self.entries.is_empty();
        let plural = |n: usize| if n == 1 { "" } else { "s" };
        let q = &self.qc;
        let count = |v: &[bool]| v.iter().filter(|&&b| b).count();
        let (ov, ch, li, mi, ma, inv) =
            (count(&q.overlap), count(&q.chars), count(&q.lines), count(&q.min_dur), count(&q.max_dur), count(&q.invalid_ts));
        let sections: [(&str, &str, String, usize, &str, QcFix); 6] = [
            (
                "Overlap & gap check",
                "Detects overlapping subtitles and subtitles with less than 80ms gap to the next. Fix trims end times \
                 to ensure at least 80ms gap, without making a subtitle shorter than the minimum duration.",
                if ov == 0 { "No overlaps or short gaps".into() } else { format!("{ov} overlap{}/gap{}", plural(ov), plural(ov)) },
                ov,
                "Fix overlaps",
                QcFix::Overlaps,
            ),
            (
                "Max chars per line",
                "Each subtitle line should be at most the configured number of characters. Fix joins all lines and \
                 rebalances text with balanced split (up to 3 more for edge cases). Unfixable entries are left for \
                 manual editing.",
                if ch == 0 { format!("All lines \u{2264} {threshold} chars") } else { format!("{ch} sub{} with long lines", plural(ch)) },
                ch,
                "Fix chars",
                QcFix::Chars,
            ),
            (
                "Line count",
                "Subtitles should have at most 2 lines. Fix merges extra lines and rebalances text within the character \
                 limit. Unfixable entries are left for manual editing.",
                if li == 0 { "All subs \u{2264} 2 lines".into() } else { format!("{li} sub{} with 3+ lines", plural(li)) },
                li,
                "Fix lines",
                QcFix::Lines,
            ),
            (
                "Min duration",
                "Subtitles shorter than the configured minimum duration are flagged. Fix extends end time into the gap \
                 before the next subtitle, or merges with the nearest neighbor if there is not enough room.",
                if mi == 0 { format!("All subs \u{2265} {min_ms}ms") } else { format!("{mi} sub{} too short", plural(mi)) },
                mi,
                "Fix min dur",
                QcFix::MinDur,
            ),
            (
                "Max duration",
                "Subtitles longer than the configured maximum duration are flagged. Fix trims the end time to the \
                 configured maximum.",
                if ma == 0 { format!("All subs \u{2264} {}s", max_ms / 1000) } else { format!("{ma} sub{} too long", plural(ma)) },
                ma,
                "Fix max dur",
                QcFix::MaxDur,
            ),
            (
                "Invalid timestamps",
                "Detects subtitles where both start and end time are 00:00:00,000. These are leftover lines from a \
                 different video (e.g. after applying auto-sync offset). Fix deletes them.",
                if inv == 0 { "All timestamps valid".into() } else { format!("{inv} sub{} at 00:00:00,000", plural(inv)) },
                inv,
                "Fix invalid ts",
                QcFix::InvalidTs,
            ),
        ];
        let page = div()
            .flex()
            .flex_col()
            .gap(s(4.))
            .children(sections.into_iter().enumerate().map(|(i, (title, tip, status, n, fix, kind))| {
                div()
                    .flex()
                    .flex_col()
                    .child(div().id(("qc-h", i)).pt(s(8.)).pb(s(8.)).font_weight(FontWeight::BOLD).tip(tip).child(title))
                    .child(
                        // Always room for exactly two lines of status: the card never
                        // changes height when the text gets longer or shorter
                        card(f)
                            .h(s(60.))
                            .px(s(14.))
                            .py(s(8.))
                            .flex()
                            .items_center()
                            .gap(s(12.))
                            .when(loaded, |d| {
                                d.child(if n > 0 {
                                    glyph(icon::CANCEL).text_color(f.critical)
                                } else {
                                    glyph(icon::CHECK_MARK).text_color(f.success)
                                })
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .line_clamp(2)
                                    .text_ellipsis()
                                    .child(if loaded { status } else { "No subtitle loaded".into() }),
                            )
                            .child(
                                Button::new(("qc-fix", i))
                                    .label(fix)
                                    .flex_none()
                                    .disabled(n == 0)
                                    .on_click(cx.listener(move |this, _, window, cx| this.qc_fix(kind, window, cx))),
                            ),
                    )
            }))
            .child(div().pt(s(12.)).text_sm().text_color(f.text2).child("Limits are set in Preferences › QC."));
        scroll_page("qc-tab", &self.sidebar_scroll[1], page)
    }
}
