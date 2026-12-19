//! gSubtitler for Windows: GPUI Kit UI over gsubtitler-core (the same logic as the GTK
//! version), video through libmpv (render API, offscreen OpenGL — see `mpv/`).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[allow(dead_code)]
mod fluent;
mod mpv;
#[allow(dead_code)]
mod shell;
#[allow(dead_code)]
mod widgets;
mod window_state;

use fluent::fluent;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    Disableable as _, TitleBar,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

actions!(gsubtitler, [OpenVideo, TogglePlay, Quit]);

struct AppView {
    video: mpv::Video,
    has_video: bool,
    file: String,
    focus: FocusHandle,
}

impl AppView {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self { video: Default::default(), has_video: false, file: String::new(), focus: cx.focus_handle() };
        this.focus.focus(window, cx);
        this.video.start(window, cx, |v: &mut Self| &mut v.video, |this, _, cx| {
            if let Some(p) = &this.video.player {
                let ev = p.drain_events();
                if ev.file_loaded {
                    this.has_video = true;
                    if let Some(info) = p.video_info() {
                        gsubtitler_core::app_log!("[video] {} {}x{} hw={:?}", info.codec, info.width, info.height, info.hwdec);
                    }
                }
                cx.notify();
            }
        });
        // Development: GSUB_VIDEO=<file> opens it at start
        if let Ok(path) = std::env::var("GSUB_VIDEO") {
            this.load(path.into(), cx);
        }
        this
    }

    fn load(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        if let Some(p) = &self.video.player {
            match p.load_file(&path.to_string_lossy()) {
                Ok(()) => self.file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                Err(e) => gsubtitler_core::app_log!("[video] {e}"),
            }
        }
        cx.notify();
    }

    fn open_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = rfd::AsyncFileDialog::new()
            .set_title("Open Video")
            .add_filter("Video", &["mkv", "mp4", "avi", "webm", "mov", "m4v", "ts", "wmv"]);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(file) = dialog.pick_file().await {
                let _ = this.update(cx, |this, cx| this.load(file.path().to_path_buf(), cx));
            }
        })
        .detach();
    }
}

fn time_label(sec: Option<f64>) -> String {
    let s = sec.unwrap_or(0.).max(0.) as u64;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

impl Render for AppView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let f = fluent(cx).clone();
        let (pos, dur, paused) = match &self.video.player {
            Some(p) => (p.position(), p.duration(), p.is_paused()),
            None => (None, None, true),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &OpenVideo, window, cx| this.open_video(window, cx)))
            .on_action(cx.listener(|this, _: &TogglePlay, _, cx| {
                if let Some(p) = &this.video.player {
                    p.toggle_pause();
                }
                cx.notify();
            }))
            .on_action(cx.listener(|_, _: &Quit, _, cx| cx.quit()))
            .bg(f.layer)
            .font_family(fluent::ui_font())
            .text_color(f.text1)
            .child(TitleBar::new().child(div().pl_3().child(format!("gSubtitler — {}", self.file))))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .bg(rgb(0x000000))
                    .child(self.video.element())
                    .when_some(self.video.error.clone(), |d, e| {
                        d.child(div().p_4().text_color(rgb(0xffffff)).child(e))
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_2()
                    .child(Button::new("open").label("Open Video").on_click(cx.listener(|this, _, window, cx| this.open_video(window, cx))))
                    .child(
                        Button::new("play")
                            .primary()
                            .label(if paused { "Play" } else { "Pause" })
                            .disabled(!self.has_video)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(p) = &this.video.player {
                                    p.toggle_pause();
                                }
                                cx.notify();
                            })),
                    )
                    .child(format!("{} / {}", time_label(pos), time_label(dur)))
                    .child(div().text_color(f.text3).child(format!("frames: {}", self.video.frames))),
            )
    }
}

fn main() {
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        cx.bind_keys([
            KeyBinding::new("ctrl-o", OpenVideo, None),
            KeyBinding::new("space", TogglePlay, None),
            KeyBinding::new("ctrl-q", Quit, None),
        ]);
        let dark = fluent::is_dark(cx.window_appearance());
        fluent::apply(dark, false, 14., cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let options = WindowOptions {
            window_bounds: Some(window_state::restore(cx)),
            window_min_size: Some(size(px(760.), px(560.))),
            ..TitleBar::window_options()
        };
        gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| AppView::new(window, cx))).detach_and_log_err(cx);
    });
}
