//! Save As (Linux: show_save_as_dialog): format, character encoding and line
//! ending (defaults from Preferences › Subtitle › Save As Defaults), then the
//! system save dialog. The saved file is loaded again so the encoding shown matches.

use crate::fluent::{Fluent, fluent, glyph_sized, icon, s};
use crate::widgets::{card, menu_item, shadow_dropdown};
use crate::AppView;
use gpui_kit::component::{
    WindowExt as _,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::*;
use gsubtitler_core::catalog;
use gsubtitler_core::settings::SETTINGS;

const FORMATS: [&str; 5] = ["SRT", "ASS", "SSA", "VTT", "SUB"];
const LINE_ENDINGS: [(&str, &str); 3] = [("LF", "LF (Unix/Linux)"), ("CRLF", "CRLF (Windows)"), ("CR", "CR (macOS classic)")];

pub struct SaveAs {
    format: usize,
    encoding: String,
    line_ending: usize,
}

impl SaveAs {
    fn row(
        &self,
        id: &'static str,
        title: &'static str,
        value: String,
        last: bool,
        f: &Fluent,
        window: &mut Window,
        cx: &mut Context<Self>,
        items: Vec<(String, bool, Box<dyn Fn(&mut SaveAs)>)>,
    ) -> impl IntoElement {
        let view = cx.entity().downgrade();
        let items = std::rc::Rc::new(items);
        let trigger = Button::new(SharedString::from(format!("{id}-trigger"))).ghost().child(
            div().flex().items_center().gap(s(8.)).child(value).child(glyph_sized(icon::CHEVRON_DOWN, 10.)),
        );
        let menu = shadow_dropdown(id, Anchor::TopRight, trigger, f, window, cx, move |mut menu, _, _| {
            menu = menu.min_w(px(220.)).max_h(px(400.)).scrollable(true);
            for (ix, (label, checked, _)) in items.iter().enumerate() {
                let (view, items) = (view.clone(), items.clone());
                menu = menu.item(menu_item(label.clone()).checked(*checked).on_click(move |_, _, cx| {
                    let _ = view.update(cx, |this, cx| {
                        (items[ix].2)(this);
                        cx.notify();
                    });
                }));
            }
            menu
        });
        div()
            .h(s(52.))
            .pl(s(14.))
            .pr(s(8.))
            .flex()
            .items_center()
            .when(!last, |d| d.border_b_1().border_color(f.divider))
            .child(div().flex_1().child(title))
            .child(menu)
    }
}

use gpui_kit::prelude::FluentBuilder as _;

impl Render for SaveAs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let f = fluent(cx).clone();
        let formats = FORMATS
            .iter()
            .enumerate()
            .map(|(i, l)| (l.to_string(), i == self.format, Box::new(move |s: &mut SaveAs| s.format = i) as Box<dyn Fn(&mut SaveAs)>))
            .collect();
        let mut ids = SETTINGS.lock().map(|s| s.subtitle_encodings.clone()).unwrap_or_default();
        if !ids.contains(&self.encoding) {
            ids.push(self.encoding.clone());
        }
        let encodings = ids
            .into_iter()
            .map(|id| {
                let checked = id == self.encoding;
                let label = catalog::encoding_label(&id);
                (label, checked, Box::new(move |s: &mut SaveAs| s.encoding = id.clone()) as Box<dyn Fn(&mut SaveAs)>)
            })
            .collect();
        let endings = LINE_ENDINGS
            .iter()
            .enumerate()
            .map(|(i, (_, l))| (l.to_string(), i == self.line_ending, Box::new(move |s: &mut SaveAs| s.line_ending = i) as Box<dyn Fn(&mut SaveAs)>))
            .collect();
        card(&f)
            .w_full()
            .child(self.row("save-as-format", "Format", FORMATS[self.format].to_string(), false, &f, window, cx, formats))
            .child(self.row("save-as-encoding", "Character Encoding", catalog::encoding_label(&self.encoding), false, &f, window, cx, encodings))
            .child(self.row("save-as-le", "Line Ending", LINE_ENDINGS[self.line_ending].1.to_string(), true, &f, window, cx, endings))
    }
}

impl AppView {
    pub fn open_save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.entries.is_empty() {
            return;
        }
        let (fmt, enc, le) = {
            let s = SETTINGS.lock().unwrap();
            (s.save_as_format.clone(), s.save_as_encoding.clone(), s.save_as_line_ending.clone())
        };
        let form = cx.new(|_| SaveAs {
            format: FORMATS.iter().position(|f| f.eq_ignore_ascii_case(&fmt)).unwrap_or(0),
            encoding: enc,
            line_ending: LINE_ENDINGS.iter().position(|(v, _)| *v == le).unwrap_or(1),
        });
        let view = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, cx| {
            let f = fluent(cx).clone();
            let (form, view) = (form.clone(), view.clone());
            let form2 = form.clone();
            dialog
                .bg(f.chrome_solid)
                .title("Save As")
                .w(px(440.))
                .child(form.clone())
                .footer(
                    div()
                        .w_full()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(Button::new("save-as-cancel").label("Cancel").min_w(px(96.)).on_click(|_, window, cx| window.close_dialog(cx)))
                        .child(Button::new("save-as-ok").label("Save").primary().min_w(px(96.)).on_click(move |_, window, cx| {
                            let s = form2.read(cx);
                            let (fmt, enc, le) =
                                (FORMATS[s.format].to_lowercase(), s.encoding.clone(), LINE_ENDINGS[s.line_ending].0.to_string());
                            window.close_dialog(cx);
                            let _ = view.update(cx, |this, cx| this.pick_save_path(fmt, enc, le, window, cx));
                        })),
                )
        });
    }

    fn pick_save_path(&mut self, fmt: String, enc: String, le: String, window: &mut Window, cx: &mut Context<Self>) {
        let suggested = self
            .sub_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| format!("{}.{}", s.to_string_lossy(), fmt))
            .unwrap_or_else(|| format!("subtitle.{}", fmt));
        let mut dialog = rfd::AsyncFileDialog::new()
            .set_title("Save As")
            .set_file_name(suggested)
            .add_filter("Subtitle Files", &["srt", "ass", "ssa", "vtt", "sub"])
            .add_filter("All Files", &["*"]);
        if let Some(dir) = self.sub_path.as_ref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(dir);
        }
        cx.spawn_in(window, async move |this, cx| {
            let Some(file) = dialog.save_file().await else { return };
            let path = file.path().to_path_buf();
            let _ = this.update_in(cx, |this, window, cx| {
                if this.save_to(&path, &fmt, &enc, &le, window, cx) {
                    // Load the saved file so encoding / line ending / content match it
                    this.load_subtitle(path, None, window, cx);
                }
            });
        })
        .detach();
    }
}
