//! Rename Subtitle Files (Linux: rename_panel.rs, right side panel over the whole
//! window, 500 px): subtitles in a folder get the name of their video (S##E##,
//! 01x02, "Epizoda 8", movie title…). Matching is gsubtitler_core::rename, shared
//! with the GTK version. Layout as the Rename panel of MKV Processor (Windows).
//! The header (title, Close) is the side panel's.

use crate::fluent::{fluent, glyph, glyph_sized, icon, s};
use crate::widgets::{ActionKind, Tip as _, action_button, card};
use gpui_kit::component::{
    Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent, InputState},
    notification::Notification,
    scroll::ScrollableElement as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use gsubtitler_core::rename::{self, RenamePair};
use std::path::PathBuf;

pub enum RenameEvent {
    /// Files were renamed: (old path, new path)
    Renamed(Vec<(PathBuf, PathBuf)>),
}

struct Editing {
    subtitle: PathBuf,
    input: Entity<InputState>,
}

pub struct RenamePanel {
    folder: Option<PathBuf>,
    pairs: Vec<RenamePair>,
    editing: Option<Editing>,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<RenameEvent> for RenamePanel {}

impl RenamePanel {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self { folder: None, pairs: Vec::new(), editing: None, scroll: ScrollHandle::new(), _subscriptions: Vec::new() }
    }

    pub fn set_folder(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.folder = Some(path);
        self.rescan(cx);
    }

    pub fn rescan(&mut self, cx: &mut Context<Self>) {
        self.editing = None;
        self._subscriptions.clear();
        self.pairs = self.folder.as_deref().map(rename::find_rename_pairs).unwrap_or_default();
        cx.notify();
    }

    fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = rfd::AsyncFileDialog::new().set_title("Choose folder");
        let dialog = match &self.folder {
            Some(dir) => dialog.set_directory(dir),
            None => dialog,
        };
        cx.spawn_in(window, async move |this, cx| {
            if let Some(folder) = dialog.pick_folder().await {
                let _ = this.update(cx, |this, cx| this.set_folder(folder.path().to_path_buf(), cx));
            }
        })
        .detach();
    }

    fn start_edit(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pair) = self.pairs.get(ix) else { return };
        let subtitle = pair.subtitle_path.clone();
        let text = shown_target(pair);
        let stem_len = text.rfind('.').unwrap_or(text.len());
        let input = cx.new(|cx| InputState::new(window, cx).default_value(text));
        self._subscriptions = vec![cx.subscribe_in(&input, window, |this, _, e: &InputEvent, window, cx| match e {
            InputEvent::PressEnter { .. } => this.save_edit(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })];
        input.update(cx, |state, cx| {
            state.focus(window, cx);
            state.set_selections(vec![(0..stem_len, false)], cx);
        });
        self.editing = Some(Editing { subtitle, input });
        cx.notify();
    }

    /// The typed name, if it can be used
    fn edit_value(&self, cx: &App) -> Option<String> {
        let editing = self.editing.as_ref()?;
        let pair = self.pairs.iter().find(|p| p.subtitle_path == editing.subtitle)?;
        let name = editing.input.read(cx).value().trim().to_string();
        rename::validate_target(pair, &name).ok().map(|_| name)
    }

    fn save_edit(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.edit_value(cx) else { return };
        if let Some(editing) = self.editing.take() {
            if let Some(p) = self.pairs.iter_mut().find(|p| p.subtitle_path == editing.subtitle) {
                let current = p.subtitle_path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                if name != current {
                    p.target_name = Some(name);
                    p.is_matched = true;
                    p.is_already_correct = false;
                }
            }
        }
        self._subscriptions.clear();
        cx.notify();
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.pairs.iter().filter(|p| p.is_matched).count();
        if count == 0 {
            return;
        }
        let this = cx.entity().downgrade();
        let body = format!("Rename {} subtitle file{} to match video names?", count, if count == 1 { "" } else { "s" });
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let f = fluent(cx).clone();
            let this = this.clone();
            let footer = div()
                .w_full()
                .flex()
                .justify_end()
                .gap_2()
                .child(Button::new("rename-cancel").label("Cancel").min_w(px(96.)).on_click(|_, window, cx| window.close_dialog(cx)))
                .child(Button::new("rename-ok").label("Rename").primary().min_w(px(96.)).on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    let _ = this.update(cx, |this, cx| this.apply(window, cx));
                }));
            alert.bg(f.card).width(px(420.)).title("Rename Subtitles").description(body.clone()).footer(footer)
        });
    }

    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let outcome = rename::apply(&self.pairs);
        let n = outcome.renamed.len();
        let text = format!("Renamed {} subtitle{}", n, if n == 1 { "" } else { "s" });
        let note = if outcome.errors.is_empty() {
            Notification::success(text)
        } else {
            Notification::error(format!("{}\n{}", text, outcome.errors.join("\n")))
        };
        crate::widgets::notify(note, !outcome.errors.is_empty(), window, cx);
        if !outcome.renamed.is_empty() {
            cx.emit(RenameEvent::Renamed(outcome.renamed));
        }
        self.rescan(cx);
    }

    fn render_row(&self, ix: usize, pair: &RenamePair, cx: &mut Context<Self>) -> AnyElement {
        let f = fluent(cx).clone();
        let sub_name = file_name(&pair.subtitle_path);
        let editing = self.editing.as_ref().filter(|e| e.subtitle == pair.subtitle_path);
        let valid = editing.is_none() || self.edit_value(cx).is_some();
        let line = |ch: char, color: Hsla| div().flex().items_center().gap(s(6.)).child(glyph_sized(ch, 12.).text_color(color));
        let name = |text: String| {
            div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis_middle().child(text)
        };
        let row = div()
            .id(("rename-row", ix))
            .w_full()
            .pl(s(12.))
            .pr(s(8.))
            .pt(s(if ix == 0 { 6. } else { 14. }))
            .pb(s(6.))
            .flex()
            .flex_col()
            .gap(s(4.))
            .when(ix > 0, |d| d.border_t_1().border_color(f.divider));

        // Already correct: video + subtitle, both ✓, nothing to edit
        if pair.is_already_correct {
            return row
                .when_some(pair.video_path.as_ref(), |d, v| {
                    d.child(line(icon::VIDEO, f.success).mb(s(4.)).text_color(f.text2).child(name(file_name(v))))
                })
                .child(line(icon::CHECK_MARK, f.success).text_color(f.text2).child(name(sub_name)))
                .into_any_element();
        }

        row
            // Video the subtitle goes with
            .when_some(pair.video_path.as_ref().filter(|_| pair.is_matched), |d, v| {
                d.child(line(icon::VIDEO, f.accent).mb(s(4.)).text_color(f.text2).child(name(file_name(v))))
            })
            // Subtitle as it is now
            .child(
                line(icon::CHEVRON_RIGHT, if pair.is_matched { f.accent } else { f.text3 })
                    .text_color(f.text2)
                    .child(name(sub_name)),
            )
            // New name + edit
            .child(
                line(
                    if pair.is_matched { icon::CHECK_MARK } else { icon::CHEVRON_RIGHT },
                    if pair.is_matched { f.success } else { f.text3 },
                )
                .when_some(editing, |d, e| {
                    d.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .rounded(px(6.))
                            .when(!valid, |d| d.border_1().border_color(f.critical))
                            .child(Input::new(&e.input).small()),
                    )
                })
                .when(editing.is_none(), |d| {
                    d.child(
                        name(shown_target(pair))
                            .when(pair.is_matched, |d| d.font_weight(FontWeight::BOLD).text_color(f.accent))
                            .when(!pair.is_matched, |d| d.text_color(f.text2)),
                    )
                })
                .child({
                    let (ch, tip) = if editing.is_some() { (icon::CHECK_MARK, "Save name") } else { (icon::EDIT, "Edit target name") };
                    div()
                        .id(("rename-edit", ix))
                        .flex_none()
                        .size(s(30.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .when(valid, |d| d.cursor_pointer().hover(|s| s.bg(f.subtle_hover)))
                        .when(!valid, |d| d.opacity(0.4))
                        .child(glyph(ch))
                        .tip(tip)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if this.editing.is_some() {
                                this.save_edit(window, cx);
                            } else {
                                this.start_edit(ix, window, cx);
                            }
                        }))
                }),
            )
            .into_any_element()
    }
}

impl Render for RenamePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let f = fluent(cx).clone();
        let folder_text: SharedString =
            self.folder.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|| "No folder".into()).into();
        let can_rename = self.pairs.iter().any(|p| p.is_matched);
        let pairs = self.pairs.clone();
        let rows: Vec<AnyElement> = pairs.iter().enumerate().map(|(ix, pair)| self.render_row(ix, pair, cx)).collect();

        div()
            .size_full()
            .flex()
            .flex_col()
            // Folder
            .child(
                div()
                    .mx(s(12.))
                    .mt(s(10.))
                    .mb(s(4.))
                    .flex()
                    .items_center()
                    .gap(s(8.))
                    .child(glyph(icon::FOLDER).text_color(f.text3))
                    .child(
                        div()
                            .id("rename-folder")
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis_start()
                            .font_weight(FontWeight::BOLD)
                            .text_color(f.text2)
                            .tip(folder_text.clone())
                            .child(folder_text),
                    )
                    .child(
                        div()
                            .id("rename-browse")
                            .flex_none()
                            .size(s(34.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|s| s.bg(f.subtle_hover))
                            .child(glyph(icon::FOLDER_OPEN).text_color(f.accent))
                            .tip("Choose folder")
                            .on_click(cx.listener(|this, _, window, cx| this.browse(window, cx))),
                    ),
            )
            // Pairs
            .child(
                card(&f).flex_1().min_h_0().mx(s(12.)).my(s(4.)).overflow_hidden().child(
                    div()
                        .relative()
                        .size_full()
                        .child(div().id("rename-list").size_full().overflow_y_scroll().track_scroll(&self.scroll).children(rows))
                        .vertical_scrollbar(&self.scroll),
                ),
            )
            // Summary and buttons
            .child(
                div()
                    .mx(s(12.))
                    .mt(s(8.))
                    .mb(s(12.))
                    .flex()
                    .flex_col()
                    .gap(s(8.))
                    .child(div().text_center().text_color(f.text2).child(rename::summary_text(&self.pairs)))
                    .child(
                        div()
                            .flex()
                            .gap(s(8.))
                            .child(
                                action_button("rename-rescan", &f, ActionKind::Destructive, "Rescan", self.folder.is_none())
                                    .flex_1()
                                    .when(self.folder.is_some(), |d| d.on_click(cx.listener(|this, _, _, cx| this.rescan(cx)))),
                            )
                            .child(
                                action_button("rename-apply", &f, ActionKind::Suggested, "Rename", !can_rename)
                                    .flex_1()
                                    .when(can_rename, |d| d.on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx)))),
                            ),
                    ),
            )
    }
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

/// Second line of a pair: the new name, or the current one when nothing matched
fn shown_target(pair: &RenamePair) -> String {
    pair.target_name.clone().unwrap_or_else(|| file_name(&pair.subtitle_path))
}
