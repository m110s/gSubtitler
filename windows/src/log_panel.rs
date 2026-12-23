//! Logs (Linux: build_log_panel, right side panel over the whole window): the
//! app_log! buffer from gsubtitler-core. Polls the buffer every 500 ms and
//! follows the end. The header (title, Clear, Close) is the side panel's.

use crate::fluent::{fluent, s};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::*;
use gsubtitler_core::log;
use std::time::Duration;

pub struct LogPanel {
    lines: Vec<SharedString>,
    len: usize,
    list: ListState,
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
        // Bottom alignment: new lines keep the end in view (Linux: auto-scroll)
        let mut this = Self { lines: Vec::new(), len: 0, list: ListState::new(0, ListAlignment::Bottom, px(400.)) };
        this.load();
        this
    }

    fn load(&mut self) {
        let text = log::snapshot();
        self.len = text.len();
        self.lines = text.lines().map(|l| SharedString::from(l.to_string())).collect();
        self.list.reset(self.lines.len());
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.load();
        cx.notify();
    }

    /// The panel opens: whole buffer, scrolled to the end
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.reload(cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        log::clear();
        self.reload(cx);
    }
}

impl Render for LogPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let f = fluent(cx).clone();
        let view = cx.entity().downgrade();
        // Long lines wrap (Linux: TextView, WrapMode::WordChar)
        let rows = list(self.list.clone(), move |ix, _, cx| {
            let line = view.upgrade().and_then(|v| v.read(cx).lines.get(ix).cloned()).unwrap_or_default();
            div().w_full().px(s(12.)).py(px(1.)).child(line).into_any_element()
        })
        .size_full();
        div()
            .size_full()
            .relative()
            .py(s(8.))
            .font_family(crate::fluent::mono_font())
            .text_xs()
            .text_color(f.text2)
            .child(rows)
            .vertical_scrollbar(&self.list)
    }
}
