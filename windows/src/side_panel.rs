//! Right side panel over the whole window, title bar included (Linux: Logs and
//! Rename Subtitle Files in OverlaySplitViews on the right). One panel at a time:
//! opening one replaces the other. Slides in from the right edge like the Rename
//! panel of MKV Processor and the piece map of Torrenter; a click on the shaded
//! part, Close or Esc closes it.

use crate::fluent::{Fluent, glyph, icon, s};
use crate::rename_panel::RenameEvent;
use crate::widgets::Tip as _;
use crate::{AppView, HEADER_HEIGHT};
use gpui_kit::component::TitleBar;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::time::Duration;

/// Linux: Logs 400–500 px, Rename 500 px
const PANEL_WIDTH: f32 = 500.;
/// Entry ease-out, exit faster and accelerating (WinUI)
const OPEN_DURATION: Duration = Duration::from_millis(250);
const CLOSE_DURATION: Duration = Duration::from_millis(170);

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum SidePanel {
    #[default]
    Logs,
    Rename,
}

impl SidePanel {
    fn title(self) -> &'static str {
        match self {
            SidePanel::Logs => "Logs",
            SidePanel::Rename => "Rename Subtitles",
        }
    }
}

/// State kept in AppView
#[derive(Default)]
pub struct SideState {
    /// Open panel
    pub open: Option<SidePanel>,
    /// Panel being drawn (also while it slides out)
    shown: SidePanel,
    closing: bool,
    /// Every open / close = new animation id (GPUI then starts it again)
    anim: u64,
}

impl AppView {
    pub fn toggle_logs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_side(SidePanel::Logs, window, cx);
    }

    pub fn toggle_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_side(SidePanel::Rename, window, cx);
    }

    fn toggle_side(&mut self, kind: SidePanel, window: &mut Window, cx: &mut Context<Self>) {
        if self.side.open == Some(kind) {
            self.close_side(window, cx);
            return;
        }
        match kind {
            SidePanel::Logs => self.log.update(cx, |log, cx| log.refresh(cx)),
            SidePanel::Rename => {
                // Folder: the video's → the subtitle's → the default of the settings
                let folder = gsubtitler_core::rename::panel_folder(self.video_path.as_deref(), self.sub_path.as_deref());
                self.rename.update(cx, |panel, cx| match folder {
                    Some(path) => panel.set_folder(path, cx),
                    None => panel.rescan(cx),
                });
            }
        }
        // The other panel is open: only the content changes, the panel stays
        if self.side.open.is_none() {
            self.side.anim += 1;
        }
        self.side.open = Some(kind);
        self.side.shown = kind;
        self.side.closing = false;
        cx.notify();
    }

    pub fn close_side(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.side.open.is_none() {
            return;
        }
        self.side.open = None;
        self.side.closing = true;
        self.side.anim += 1;
        let anim = self.side.anim;
        self.focus.focus(window, cx);
        cx.notify();
        // After the animation the panel is not drawn any more (unless opened again meanwhile)
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CLOSE_DURATION).await;
            this.update(cx, |this, cx| {
                if this.side.anim == anim {
                    this.side.closing = false;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Subtitles renamed: the loaded one under its new name, or the one that now
    /// matches the loaded video (Linux reloads the video for that)
    pub fn on_rename_event(&mut self, event: &RenameEvent, window: &mut Window, cx: &mut Context<Self>) {
        let RenameEvent::Renamed(ops) = event;
        if let Some(current) = self.sub_path.clone() {
            if let Some((_, to)) = ops.iter().find(|(from, _)| *from == current) {
                if !self.modified {
                    self.load_subtitle(to.clone(), None, window, cx);
                } else {
                    self.sub_path = Some(to.clone());
                }
                return;
            }
        }
        let Some(video) = self.video_path.clone() else { return };
        if let Some(sub) = gsubtitler_core::subfile::find_matching_subtitle(&video) {
            if ops.iter().any(|(_, to)| *to == sub) && self.sub_path.as_ref() != Some(&sub) && !self.modified {
                self.auto_loading = true;
                self.load_subtitle(sub, None, window, cx);
                self.auto_loading = false;
            }
        }
    }

    pub fn render_side_panel(&self, f: &Fluent, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.side.open.is_none() && !self.side.closing {
            return None;
        }
        let kind = self.side.shown;
        let open = self.side.open.is_some();
        // Header: TitleBar without window buttons (it only moves the window) — the
        // panel covers the window buttons, ✕ there would close the app, so a red
        // "Close" (as the piece map of Torrenter). The title is centred on the panel.
        let header = div()
            .relative()
            .flex_none()
            .child(TitleBar::new().window_controls(false).pl_0().h(s(HEADER_HEIGHT)).bg(f.chrome_solid).border_color(f.stroke))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().text_base().font_weight(FontWeight::BOLD).child(kind.title())),
            )
            // Logs: Clear on the left (Linux: header start)
            .when(kind == SidePanel::Logs, |d| {
                d.child(
                    div()
                        .id("side-clear-log")
                        .tip("Clear log")
                        .absolute()
                        .left(s(8.))
                        .top(s(8.))
                        .size(s(HEADER_HEIGHT - 16.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|st| st.bg(f.subtle_hover))
                        .child(glyph(icon::DELETE))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.log.update(cx, |log, cx| log.clear(cx));
                            }),
                        ),
                )
            })
            .child(
                // Mouse down: in the Windows title bar the release is taken by the system
                div()
                    .id("side-close")
                    .tip("Close panel (Esc)")
                    .absolute()
                    .right(s(8.))
                    .top(s(8.))
                    .h(s(HEADER_HEIGHT - 16.))
                    .px(s(12.))
                    .flex()
                    .items_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|st| st.bg(f.critical.opacity(0.1)))
                    .text_color(f.critical)
                    .font_weight(FontWeight::BOLD)
                    .child("Close")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.close_side(window, cx);
                        }),
                    ),
            );
        let body: AnyElement = match kind {
            SidePanel::Logs => self.log.clone().into_any_element(),
            SidePanel::Rename => self.rename.clone().into_any_element(),
        };
        let animation = if open {
            Animation::new(OPEN_DURATION).with_easing(ease_out_quint())
        } else {
            Animation::new(CLOSE_DURATION).with_easing(|t: f32| t * t * t)
        };
        let progress = move |delta: f32| if open { delta } else { 1. - delta };
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    // A click outside closes it; occlude: the title bar is below — the
                    // click closes the panel instead of moving the window
                    div()
                        .id("side-shade")
                        .absolute()
                        .inset_0()
                        .when(open, |d| {
                            d.occlude().on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.close_side(window, cx);
                                }),
                            )
                        })
                        .with_animation(
                            ElementId::NamedInteger("side-shade".into(), self.side.anim),
                            animation.clone(),
                            move |d, delta| d.bg(black().opacity(0.25 * progress(delta))),
                        ),
                )
                .child(
                    div()
                        .id("side-panel")
                        .when(open, |d| d.occlude())
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .w(px(PANEL_WIDTH))
                        .flex()
                        .flex_col()
                        .bg(f.layer_solid)
                        .border_l_1()
                        .border_color(f.stroke)
                        .shadow_lg()
                        .child(header)
                        .child(div().flex_1().min_h_0().child(body))
                        .with_animation(
                            ElementId::NamedInteger("side-panel".into(), self.side.anim),
                            animation,
                            move |d, delta| d.right(px(-PANEL_WIDTH * (1. - progress(delta)))),
                        ),
                )
                .into_any_element(),
        )
    }
}
