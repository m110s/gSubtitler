//! Middle column (Linux: AdwNavigationPage "Video"): the video, the position slider,
//! the transport toolbar (time, audio track, seek buttons, subtitle track, duration),
//! the waveform, Clear / Apply sync and the status bar (file, format, decoder).

use crate::fluent::{Fluent, glyph, glyph_sized, icon, s};
use crate::widgets::{ActionKind, Tip as _, action_button, menu_item};
use crate::{Analysis, AppView, mpv};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::Sizable as _;
use gsubtitler_core::settings::SETTINGS;

/// "05:39" under an hour, "1:02:03" above
pub fn clock(sec: f64) -> String {
    let t = sec.max(0.) as u64;
    if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60) } else { format!("{:02}:{:02}", t / 60, t % 60) }
}

const WAVEFORM_HEIGHT: f32 = 140.;

impl AppView {
    pub fn render_center(&self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .relative()
            .child(mpv::background(f.layer, self.video.read(cx).video.hole.clone()))
            .child(self.render_video_area(f, cx))
            .child(self.render_seek_bar(f, cx))
            .child(self.render_transport(f, window, cx))
            .child(self.render_waveform_card(f, cx))
            .child(self.render_sync_buttons(f, cx))
            .child(self.render_video_status(f))
    }

    fn render_video_area(&self, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        let draggable = SETTINGS.lock().map(|s| s.video_area_draggable).unwrap_or(false);
        let see_through = self.video.read(cx).video.see_through();
        let osd = self.volume_osd.is_some().then(|| format!("Volume: {}%", self.volume.round() as i64));
        div()
            .id("video-area")
            .flex_1()
            .min_h(s(120.))
            .mx(s(12.))
            .mt(s(12.))
            .rounded(px(12.))
            .overflow_hidden()
            .when(!see_through, |d| d.bg(rgb(0x000000)))
            .relative()
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                let dy = f32::from(e.delta.pixel_delta(px(20.)).y);
                if dy != 0. {
                    this.change_volume(if dy > 0. { 5. } else { -5. }, cx);
                }
            }))
            .when(draggable, |d| {
                d.on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
            })
            .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                if e.click_count() == 2 {
                    this.toggle_playback(cx);
                }
            }))
            .child(self.video.clone())
            .when(!self.has_video, |d| {
                let (title, text) = match &self.video_error {
                    Some(e) => ("Video unavailable", e.clone()),
                    None => ("No Video", "Open a video (Ctrl+O) or drop a video or subtitle here".to_string()),
                };
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(s(8.))
                        .text_color(rgb(0xbbbbbb))
                        .child(glyph_sized(icon::VIDEO, 40.).text_color(rgb(0x777777)))
                        .child(div().text_size(s(20.)).font_weight(FontWeight::BOLD).text_color(rgb(0xeeeeee)).child(title))
                        .child(div().px(s(24.)).text_center().child(text)),
                )
            })
            .when_some(osd, |d, text| {
                d.child(
                    div()
                        .absolute()
                        .top(s(32.))
                        .right(s(32.))
                        .text_size(s(20.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xffffff))
                        .child(text),
                )
            })
            .when(!f.dark, |d| d.border_1().border_color(f.stroke))
    }

    /// Position slider (Linux: GtkScale #position_scale), time under the pointer
    fn render_seek_bar(&self, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        let frac = if self.duration > 0. { (self.position / self.duration).clamp(0., 1.) as f32 } else { 0. };
        let enabled = self.has_video && self.duration > 0.;
        let hover = self.seek_hover.filter(|_| enabled);
        let view = cx.entity().downgrade();
        let (accent, track, thumb_bg, stroke) = (f.accent, f.text3.opacity(0.45), f.card, f.stroke);
        let duration = self.duration;
        div()
            .relative()
            .h(s(28.))
            .mx(s(18.))
            .mt(s(10.))
            .child(
                canvas(
                    |bounds, _, _| bounds,
                    move |bounds, _, window, _| {
                        let mid = bounds.center().y;
                        let w = bounds.size.width;
                        let track_b = Bounds::new(point(bounds.origin.x, mid - px(2.)), size(w, px(4.)));
                        window.paint_quad(fill(track_b, track).corner_radii(px(2.)));
                        if enabled {
                            let done = Bounds::new(track_b.origin, size(w * frac, px(4.)));
                            window.paint_quad(fill(done, accent).corner_radii(px(2.)));
                            // WinUI thumb: card-coloured circle with the accent dot
                            let cx0 = bounds.origin.x + w * frac;
                            let outer = Bounds::centered_at(point(cx0, mid), size(px(18.), px(18.)));
                            window.paint_quad(
                                fill(outer, thumb_bg).corner_radii(px(9.)).border_widths(px(1.)).border_color(stroke),
                            );
                            let inner = Bounds::centered_at(point(cx0, mid), size(px(10.), px(10.)));
                            window.paint_quad(fill(inner, accent).corner_radii(px(5.)));
                        }
                        let frac_at = move |x: Pixels| ((x - bounds.origin.x) / w).clamp(0., 1.);
                        let v = view.clone();
                        window.on_mouse_event(move |e: &MouseDownEvent, phase, _, cx| {
                            if phase.bubble() && enabled && e.button == MouseButton::Left && bounds.contains(&e.position) {
                                let fr = frac_at(e.position.x);
                                let _ = v.update(cx, |this, cx| {
                                    this.seek_drag = true;
                                    this.seek_to(fr as f64 * duration, cx);
                                });
                                cx.stop_propagation();
                            }
                        });
                        let v = view.clone();
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                            if !phase.bubble() {
                                return;
                            }
                            let fr = frac_at(e.position.x);
                            let inside = bounds.contains(&e.position);
                            let _ = v.update(cx, |this, cx| {
                                if this.seek_drag && e.pressed_button == Some(MouseButton::Left) {
                                    this.seek_hover = Some(fr);
                                    this.seek_to(fr as f64 * duration, cx);
                                } else {
                                    let h = inside.then_some(fr);
                                    if this.seek_hover != h {
                                        this.seek_hover = h;
                                        cx.notify();
                                    }
                                }
                            });
                        });
                        let v = view.clone();
                        window.on_mouse_event(move |e: &MouseUpEvent, _, _, cx| {
                            if e.button == MouseButton::Left {
                                let _ = v.update(cx, |this, cx| {
                                    if this.seek_drag {
                                        this.seek_drag = false;
                                        cx.notify();
                                    }
                                });
                            }
                        });
                    },
                )
                .size_full(),
            )
            .when_some(hover, |d, fr| {
                d.child(
                    div()
                        .absolute()
                        .bottom(s(24.))
                        .left(relative(fr))
                        .ml(s(-34.))
                        .w(s(68.))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .px(s(8.))
                                .py(s(3.))
                                .rounded(px(6.))
                                .bg(f.card)
                                .border_1()
                                .border_color(f.stroke)
                                .text_sm()
                                .font_family(crate::fluent::mono_font())
                                .child(clock(fr as f64 * self.duration)),
                        ),
                )
            })
    }

    fn render_transport(&self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = self.has_video;
        let view = cx.entity().downgrade();
        let accent = f.accent;
        let seek_btn = move |id: &'static str, ch: char, tip: &'static str, delta: f64| {
            let view = view.clone();
            Button::new(id)
                .ghost()
                .tooltip(tip)
                .disabled(!enabled)
                .child(glyph(ch).text_color(accent))
                .on_click(move |_, _, cx| {
                    let _ = view.update(cx, |this, cx| this.seek_relative(delta, cx));
                })
        };
        let audio_menu = self.audio_track_menu(f, window, cx);
        let mono = crate::fluent::mono_font();
        div()
            .relative()
            .h(s(44.))
            .mx(s(12.))
            .flex()
            .items_center()
            .child(div().w(s(64.)).font_family(mono.clone()).child(clock(self.position)))
            .child(audio_menu)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_center()
                    .gap(s(2.))
                    .child(seek_btn("back-5s", icon::PREVIOUS, "-5s (Shift+←)", -5.))
                    .child(seek_btn("back-1s", icon::REWIND, "-1s (←)", -1.))
                    .child(seek_btn("back-100ms", icon::CHEVRON_LEFT, "-100ms (Ctrl+←)", -0.1))
                    .child(
                        Button::new("play-pause")
                            .ghost()
                            .tooltip("Play/Pause (Space)")
                            .disabled(!enabled)
                            .child(glyph(if self.paused { icon::PLAY } else { icon::PAUSE }).text_color(f.accent))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_playback(cx))),
                    )
                    .child(seek_btn("fwd-100ms", icon::CHEVRON_RIGHT, "+100ms (Ctrl+→)", 0.1))
                    .child(seek_btn("fwd-1s", icon::FAST_FORWARD, "+1s (→)", 1.))
                    .child(seek_btn("fwd-5s", icon::NEXT, "+5s (Shift+→)", 5.)),
            )
            .child(self.subtitle_track_menu(f, window, cx))
            .child(div().w(s(64.)).flex().justify_end().font_family(mono).child(clock(self.duration)))
    }

    fn audio_track_menu(&self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tracks = self.audio_tracks.clone();
        let current = self.current_aid;
        let view = cx.entity().downgrade();
        let trigger = Button::new("audio-tracks")
            .ghost()
            .tooltip("Audio Track")
            .disabled(tracks.is_empty())
            .child(glyph(icon::EQUALIZER).text_color(f.accent));
        crate::widgets::shadow_dropdown("audio-tracks-popup", Anchor::BottomLeft, trigger, f, window, cx, move |mut menu, _, _| {
            menu = menu.min_w(px(260.)).max_h(px(450.)).scrollable(true);
            for t in &tracks {
                let id = t.id;
                let v = view.clone();
                let mut label = t.display_name();
                if t.is_commentary() {
                    label.push_str(" (commentary)");
                }
                menu = menu.item(menu_item(label).checked(t.id == current).on_click(move |_, _, cx| {
                    let _ = v.update(cx, |this, cx| this.select_audio_track(id, cx));
                }));
            }
            menu
        })
        .into_any_element()
    }

    fn subtitle_track_menu(&self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tracks = self.sub_tracks.clone();
        let current = self.current_sid;
        let view = cx.entity().downgrade();
        let trigger = Button::new("subtitle-tracks")
            .ghost()
            .tooltip("Subtitle Track")
            .disabled(!self.has_video)
            .child(glyph(icon::CLOSED_CAPTION).text_color(f.accent));
        crate::widgets::shadow_dropdown("subtitle-tracks-popup", Anchor::BottomRight, trigger, f, window, cx, move |mut menu, _, _| {
            menu = menu.min_w(px(260.)).max_h(px(450.)).scrollable(true);
            let v = view.clone();
            menu = menu.item(menu_item("Off").checked(current <= 0).on_click(move |_, _, cx| {
                let _ = v.update(cx, |this, cx| this.select_subtitle_track(0, cx));
            }));
            for t in &tracks {
                let id = t.id;
                let v = view.clone();
                menu = menu.item(menu_item(t.display_name()).checked(t.id == current).on_click(move |_, _, cx| {
                    let _ = v.update(cx, |this, cx| this.select_subtitle_track(id, cx));
                }));
            }
            menu
        })
        .into_any_element()
    }

    fn render_waveform_card(&self, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        let show_analyze = self.has_video && self.analysis == Analysis::Idle && self.sync_mode != 0;
        // While the audio is analysed: empty card with a large spinner (Linux: waveform_area_spinner, 32 px)
        let analysing = self.has_video && self.analysis == Analysis::Loading && self.sync_mode != 0;
        div()
            .relative()
            .h(s(WAVEFORM_HEIGHT))
            .mx(s(12.))
            .rounded(px(8.))
            .overflow_hidden()
            .border_1()
            .border_color(f.stroke)
            .bg(f.card)
            // Without a video, and before the analysis, the card is empty apart from the
            // button (no playhead, zones, subtitle blocks or offset label)
            .when(self.has_video && !show_analyze && !analysing, |d| d.child(self.render_waveform(f, cx)))
            .when(analysing, |d| {
                d.child(
                    div()
                        .id("waveform-analysing")
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .tip("Analyzing audio…")
                        .child(
                            gpui_kit::component::spinner::Spinner::new()
                                .color(f.accent)
                                .with_size(gpui_kit::component::Size::Size(px(32.))),
                        ),
                )
            })
            .when(show_analyze, |d| {
                d.child(
                    div().absolute().inset_0().flex().items_center().justify_center().child(
                        div()
                            .id("analyze-audio")
                            .px(s(16.))
                            .py(s(7.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(f.text3)
                            .cursor_pointer()
                            .text_color(f.text2)
                            .hover(|d| d.text_color(f.accent).border_color(f.accent))
                            .tip("Extract the audio and detect speech (Silero VAD) for the waveform and Auto sync")
                            .on_click(cx.listener(|this, _, _, cx| this.start_analysis(cx)))
                            .child(crate::widgets::icon_label(glyph(icon::EQUALIZER), "Analyze Audio")),
                    ),
                )
            })
    }

    /// Clear sync / Apply sync (Linux: 260 px each, centred)
    fn render_sync_buttons(&self, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        let n = self.sync_points.len();
        let (can_clear, can_apply) = (n > 0, n >= 2);
        div()
            .flex()
            .justify_center()
            .gap(s(16.))
            .py(s(12.))
            .child(
                action_button("clear-sync", f, ActionKind::Destructive, "Clear sync", !can_clear)
                    .w(s(260.))
                    .tip("Remove all sync points")
                    .when(can_clear, |d| d.on_click(cx.listener(|this, _, _, cx| this.clear_sync_points(cx)))),
            )
            .child(
                action_button("apply-sync", f, ActionKind::Suggested, "Apply sync", !can_apply)
                    .w(s(260.))
                    .tip("Shift all lines through the sync points (needs at least 2)")
                    .when(can_apply, |d| d.on_click(cx.listener(|this, _, window, cx| this.apply_sync(window, cx)))),
            )
    }

    /// Status bar: file name | "MKV · HEVC 10-bit HDR · 2160p" + VAAPI / SW badge
    fn render_video_status(&self, f: &Fluent) -> impl IntoElement {
        let name = self.video_path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string());
        let path = self.video_path.as_ref().map(|p| p.display().to_string());
        let container = self
            .video_path
            .as_ref()
            .and_then(|p| p.extension())
            .map(|e| e.to_string_lossy().to_string())
            .unwrap_or_default();
        div()
            .h(s(38.))
            .px(s(18.))
            .flex()
            .items_center()
            .gap(s(12.))
            .text_sm()
            .text_color(f.text2)
            .child(
                div()
                    .id("video-file-name")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when_some(name.clone().zip(path), |d, (n, p)| d.tip(format!("{}\n\n{}", n, p)))
                    .child(name.unwrap_or_default()),
            )
            .when_some(self.video_info.clone(), |d, info| {
                let hw = info.hwdec.is_some();
                d.child(
                    div()
                        .id("video-codec")
                        .font_family(crate::fluent::mono_font())
                        .tip(info.tooltip())
                        .child(info.summary(&container)),
                )
                .child(
                    div()
                        .id("video-hwdec")
                        .font_family(crate::fluent::mono_font())
                        .font_weight(FontWeight::BOLD)
                        .text_color(if hw { f.success } else { rgb(0xc77c02).into() })
                        .tip(info.tooltip())
                        .child(info.badge()),
                )
            })
    }
}
