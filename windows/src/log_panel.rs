//! Logs (Linux: build_log_panel in an overlay split view): the app_log! buffer
//! from gsubtitler-core, slides over the left part of the window below the title
//! bar. Polls the buffer every 500 ms and follows the end.

use crate::fluent::{Fluent, fluent, glyph, icon, s};
use crate::{AppView, HEADER_HEIGHT};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use gsubtitler_core::log;
use std::time::Duration;

const WIDTH: f32 = 560.;

pub struct LogPanel {
    lines: Vec<SharedString>,
    len: usize,
    scroll: UniformListScrollHandle,
}

impl LogPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                let Ok(()) = this.update(cx, |this, cx| {
                    if log::len() != this.len {
                        this.reload(cx);
                    }
                }) else {
                    break;
                };
            }
        })
        .detach();
        let mut this = Self { lines: Vec::new(), len: 0, scroll: UniformListScrollHandle::new() };
        this.load();
        this
    }

    fn load(&mut self) {
        let text = log::snapshot();
        self.len = text.len();
        self.lines = text.lines().map(|l| SharedString::from(l.to_string())).collect();
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.load();
        if !self.lines.is_empty() {
            self.scroll.scroll_to_item(self.lines.len() - 1, ScrollStrategy::Top);
        }
        cx.notify();
    }

    /// The panel opens: whole buffer, scrolled to the end
    pub fn refresh(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.reload(cx);
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        log::clear();
        self.reload(cx);
    }
}

impl Render for LogPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let f = fluent(cx).clone();
        let lines = self.lines.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(s(44.))
                    .px(s(12.))
                    .flex()
                    .items_center()
                    .border_b_1()
                    .border_color(f.divider)
                    .child(div().flex_1().font_weight(FontWeight::BOLD).child("Logs"))
                    .child(
                        Button::new("log-clear")
                            .ghost()
                            .tooltip("Clear")
                            .child(glyph(icon::DELETE))
                            .on_click(cx.listener(|this, _, _, cx| this.clear(cx))),
                    ),
            )
            .child(
                div().flex_1().min_h_0().p(s(8.)).font_family(crate::fluent::mono_font()).text_xs().child(
                    uniform_list("log-lines", lines.len(), move |range, _, _| {
                        range.map(|i| div().whitespace_nowrap().child(lines[i].clone())).collect()
                    })
                    .size_full()
                    .track_scroll(&self.scroll),
                ),
            )
    }
}

impl AppView {
    pub fn render_log_overlay(&self, f: &Fluent, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("log-overlay")
            .absolute()
            .top(s(HEADER_HEIGHT))
            .left_0()
            .bottom_0()
            .w(s(WIDTH))
            .bg(f.chrome_solid)
            .border_r_1()
            .border_color(f.stroke)
            .shadow_lg()
            .occlude()
            .child(self.log.clone())
    }
}
