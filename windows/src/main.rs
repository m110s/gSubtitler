//! gSubtitler for Windows: GPUI Kit UI over gsubtitler-core (the same logic as the GTK
//! version), video through libmpv (render API, offscreen OpenGL — see `mpv/`).
//!
//! The layout follows the Linux version: left sidebar (Sync / Subs / QC tabs), in the
//! middle the video with its controls, waveform and manual sync, on the right the
//! subtitle list. One title bar holds the three header bars (Adwaita has three).
//! `AppView` holds the state; its `impl` is split by area into the modules below.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod about;
mod autosync_ui;
mod center;
#[allow(dead_code)]
mod fluent;
mod log_panel;
mod rename_panel;
mod side_panel;
mod mpv;
mod recent;
mod save_as;
mod search;
#[allow(dead_code)]
mod shell;
mod shortcuts;
mod settings;
#[allow(dead_code)]
mod settings_ui;
mod sidebar;
mod single_instance;
mod subs;
mod subtitle_panel;
mod video;
mod waveform_view;
#[allow(dead_code)]
mod widgets;
mod window_state;
mod zip_picker;

use fluent::{Fluent, fluent, glyph, icon, s};
use gpui_kit::component::{
    TitleBar,
    button::{Button, ButtonVariants as _},
    notification::Notification,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use gsubtitler_core::app_log;
use gsubtitler_core::settings::SETTINGS;
use gsubtitler_core::utils::{SubtitleEntry, SyncPoint};
use recent::{RecentEvent, RecentKind, RecentList};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex};
use widgets::{menu_item, sidebar_title_shade};

actions!(
    gsubtitler,
    [
        OpenVideo,
        OpenSubtitle,
        Save,
        SaveAs,
        CloseVideo,
        RenameSubtitles,
        ToggleLogs,
        Settings,
        ShowShortcuts,
        About,
        Quit,
        PlayPause,
        SeekBack1,
        SeekFwd1,
        SeekBack5,
        SeekFwd5,
        SeekBack100,
        SeekFwd100,
        ToggleStats,
        ToggleSidebar,
        EditSubtitle,
        DeleteSubtitle,
        SelectPrev,
        SelectNext,
        ClosePanel,
    ]
);

/// Adwaita HeaderBar
pub const HEADER_HEIGHT: f32 = 47.;
/// Linux: left sidebar 340 px (fixed)
pub const SIDEBAR_WIDTH: f32 = 340.;
/// Linux: right panel = 0.38 × (window − left sidebar), at least 400
const SUBS_FRACTION: f32 = 0.38;
const SUBS_MIN: f32 = 400.;
/// Key context of the player shortcuts (Input has its own, so typing is not caught)
pub const PLAYER_CONTEXT: &str = "Player";
pub const LIST_CONTEXT: &str = "SubtitleList";

/// Waveform zoom steps (Linux: 5 s … 1 h)
pub const ZOOM_LEVELS: [(f64, &str); 8] = [
    (5_000., "5s"),
    (10_000., "10s"),
    (20_000., "20s"),
    (60_000., "1m"),
    (300_000., "5m"),
    (900_000., "15m"),
    (1_800_000., "30m"),
    (3_600_000., "1h"),
];

/// Audio analysis (Linux: waveform state 0 idle / 1 loading / 2 done)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Analysis {
    Idle,
    Loading,
    Done,
}

/// Waveform + VAD data, filled by the analysis thread
#[derive(Default)]
pub struct WaveformState {
    pub data: Arc<Mutex<Option<gsubtitler_core::waveform::WaveformData>>>,
    pub vad: Arc<Mutex<Option<Vec<gsubtitler_core::waveform::VadSegment>>>>,
    pub loading: Arc<AtomicBool>,
    pub generation: Arc<AtomicU64>,
    pub zoom: usize,
    /// Drag offset of the selected subtitle block (ms), the orange marker
    pub sub_drag_ms: f64,
    /// Dragging the selected block: (x at press, offset at press)
    pub drag: Option<(f32, f64)>,
}

/// Auto sync results (Linux: auto_sync_* fields)
#[derive(Default)]
pub struct AutoSync {
    pub offset: Option<gsubtitler_core::autosync::GlobalSync>,
    pub fps: Option<gsubtitler_core::autosync::GlobalSync>,
    pub piecewise: Option<gsubtitler_core::utils::PiecewiseResult>,
    /// 0 offset, 1 FPS, 2 piecewise
    pub choice: usize,
    pub searching: bool,
    /// Results of an older search are dropped (new subtitle, Apply)
    pub generation: u64,
}

/// Open right-click menu (own instead of `context_menu`, to have a shadow)
pub struct CtxMenu {
    pub menu: Entity<gpui_kit::component::menu::PopupMenu>,
    pub position: Point<Pixels>,
    _sub: Subscription,
}

pub struct AppView {
    // ── Video ──
    pub video: Entity<video::VideoView>,
    pub player: Option<Rc<mpv::Player>>,
    pub video_error: Option<String>,
    pub video_path: Option<PathBuf>,
    pub has_video: bool,
    /// FILE_LOADED arrived: sub-add works
    pub video_file_loaded: bool,
    pub video_info: Option<gsubtitler_core::media::VideoInfo>,
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
    pub audio_tracks: Vec<gsubtitler_core::media::AudioTrack>,
    pub sub_tracks: Vec<gsubtitler_core::media::SubtitleTrack>,
    pub current_aid: i64,
    pub current_sid: i64,
    /// ffmpeg -map a:N for the analysis
    pub audio_stream: usize,
    pub volume: f64,
    pub volume_osd: Option<std::time::Instant>,
    pub stats_on: bool,
    /// Seek throttle: last seek and the position waiting for its turn
    pub last_seek: Option<std::time::Instant>,
    pub pending_seek: Option<f64>,
    pub smoothness: mpv::Smoothness,
    /// Hovered position on the seek bar (fraction 0..1)
    pub seek_hover: Option<f32>,
    pub seek_drag: bool,

    // ── Subtitle ──
    pub sub_path: Option<PathBuf>,
    pub entries: Vec<SubtitleEntry>,
    pub encoding: String,
    pub encoding_tooltip: String,
    pub line_ending: String,
    pub modified: bool,
    pub temp_path: Option<PathBuf>,
    pub ext_sub_track_id: Option<i64>,
    pub selected: Option<usize>,
    pub double_clicked: Option<usize>,
    pub sync_points: Vec<SyncPoint>,
    pub list_state: ListState,
    pub vad_scores: Vec<u8>,
    pub qc: gsubtitler_core::qc::Flags,
    pub qc_filter: u8,
    pub qc_filter_open: bool,
    pub qc_reveal: widgets::Reveal,
    pub char_fix_applied: bool,
    /// Loading a subtitle from the video (or the other way round): don't clear
    pub auto_loading: bool,

    // ── Waveform / sync ──
    pub wf: WaveformState,
    pub analysis: Analysis,
    pub sync_mode: u8,
    pub auto: AutoSync,

    // ── Sidebar ──
    pub sidebar_open: bool,
    pub sidebar_tab: usize,
    /// Sync and QC pages of the sidebar
    pub sidebar_scroll: [ScrollHandle; 2],
    pub search: search::SearchState,
    pub log: Entity<log_panel::LogPanel>,
    pub rename: Entity<rename_panel::RenamePanel>,
    /// Logs / Rename Subtitles panel on the right
    pub side: side_panel::SideState,
    /// Jump button of the subtitle list: animated scroll
    pub list_jump: std::cell::Cell<Option<subtitle_panel::JumpAnim>>,
    pub recent_videos: Entity<RecentList>,
    pub recent_subtitles: Entity<RecentList>,
    pub ctx_menu: Option<CtxMenu>,
    /// Settings over the whole window (settings.rs)
    pub settings: Option<Entity<settings::SettingsView>>,

    pub focus: FocusHandle,
    pub list_focus: FocusHandle,
    dark: bool,
    mica: bool,
    _subscriptions: Vec<Subscription>,
}

impl AppView {
    fn new(
        dark: bool,
        mica: bool,
        messages: Option<futures::channel::mpsc::UnboundedReceiver<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let this_weak = cx.entity().downgrade();
        if mpv::native_window() {
            // The kit's root paints the theme background over the whole window (without Mica);
            // `mpv::background` does that instead, around the video
            window.defer(cx, |window, cx| {
                gpui_kit::base::Root::update(window, cx, |root, _, cx| {
                    root.style().background = Some(gpui_kit::transparent_black().into());
                    cx.notify();
                })
            });
        }
        let video = cx.new(|cx| video::VideoView::new(this_weak.clone(), window, cx));
        let (player, video_error) = {
            let v = video.read(cx);
            (v.video.player.clone(), v.video.error.clone())
        };
        let recent_videos = cx.new(|cx| RecentList::new(RecentKind::Video, window, cx));
        let recent_subtitles = cx.new(|cx| RecentList::new(RecentKind::Subtitle, window, cx));
        let log = cx.new(|cx| log_panel::LogPanel::new(window, cx));
        let rename = cx.new(rename_panel::RenamePanel::new);
        let search = search::SearchState::new(window, cx);
        let subscriptions = vec![
            cx.observe_window_appearance(window, |this: &mut Self, window, cx| this.apply_theme(window, cx)),
            cx.subscribe_in(&recent_videos, window, Self::on_recent),
            cx.subscribe_in(&recent_subtitles, window, Self::on_recent),
            cx.subscribe_in(&rename, window, |this, _, e, window, cx| this.on_rename_event(e, window, cx)),
        ];
        let focus = cx.focus_handle();
        let list_focus = cx.focus_handle();
        focus.focus(window, cx);

        let mut this = Self {
            video,
            player,
            video_error,
            video_path: None,
            has_video: false,
            video_file_loaded: false,
            video_info: None,
            position: 0.,
            duration: 0.,
            paused: true,
            audio_tracks: Vec::new(),
            sub_tracks: Vec::new(),
            current_aid: 0,
            current_sid: 0,
            audio_stream: 0,
            volume: 100.,
            volume_osd: None,
            stats_on: false,
            last_seek: None,
            pending_seek: None,
            smoothness: Default::default(),
            seek_hover: None,
            seek_drag: false,
            sub_path: None,
            entries: Vec::new(),
            encoding: "utf-8".into(),
            encoding_tooltip: String::new(),
            line_ending: "LF".into(),
            modified: false,
            temp_path: None,
            ext_sub_track_id: None,
            selected: None,
            double_clicked: None,
            sync_points: Vec::new(),
            // Measure every row (Linux: GtkListBox): the scrollbar is right from the start
            list_state: ListState::new(0, ListAlignment::Top, px(400.)).measure_all(),
            vad_scores: Vec::new(),
            qc: Default::default(),
            qc_filter: 0,
            qc_filter_open: false,
            qc_reveal: Default::default(),
            char_fix_applied: false,
            auto_loading: false,
            wf: WaveformState { zoom: 1, ..Default::default() },
            analysis: Analysis::Idle,
            sync_mode: 2,
            auto: Default::default(),
            sidebar_open: true,
            sidebar_tab: 0,
            sidebar_scroll: Default::default(),
            search,
            log,
            rename,
            side: Default::default(),
            list_jump: Default::default(),
            recent_videos,
            recent_subtitles,
            ctx_menu: None,
            settings: None,
            focus,
            list_focus,
            dark,
            mica,
            _subscriptions: subscriptions,
        };
        this.subscribe_search(window, cx);
        this.start_tick(window, cx);
        window.on_window_should_close(cx, |window, _| {
            on_close(window);
            true
        });

        // gsubtitler.exe <video | subtitle> ("Open with"); GSUB_VIDEO for development
        let arg = std::env::args().nth(1).or_else(|| std::env::var("GSUB_VIDEO").ok());
        if let Some(arg) = arg {
            this.open_path(PathBuf::from(arg), window, cx);
        }
        if let Ok(sub) = std::env::var("GSUB_SUBTITLE") {
            this.load_subtitle(PathBuf::from(sub), None, window, cx);
        }
        // GSUB_PREFS=<page>|add for development
        if let Ok(page) = std::env::var("GSUB_PREFS") {
            let app = cx.weak_entity();
            window.defer(cx, move |window, cx| {
                let _ = app.update(cx, |app, cx| app.open_settings_page(&page, window, cx));
            });
        }
        // Later launches (single instance): window to the front, open their file
        if let Some(mut messages) = messages {
            cx.spawn_in(window, async move |this, cx| {
                use futures::StreamExt as _;
                while let Some(message) = messages.next().await {
                    let ok = this.update_in(cx, |this, window, cx| {
                        window.activate_window();
                        if !message.is_empty() {
                            this.open_path(PathBuf::from(message), window, cx);
                        }
                    });
                    if ok.is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        this
    }

    /// A file from the command line / Explorer / drag and drop: video or subtitle
    pub fn open_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.close_settings(window, cx);
        if gsubtitler_core::utils::is_subtitle_file(&path) {
            self.load_subtitle(path, None, window, cx);
        } else if gsubtitler_core::utils::is_video_file(&path) {
            self.load_video(path, window, cx);
        } else {
            self.toast(format!("Unsupported file: {}", path.display()), window, cx);
        }
    }

    fn on_recent(&mut self, _: &Entity<RecentList>, event: &RecentEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            RecentEvent::Open(path) => self.open_path(path.clone(), window, cx),
            RecentEvent::Pick(RecentKind::Video) => self.pick_video(window, cx),
            RecentEvent::Pick(RecentKind::Subtitle) => self.pick_subtitle(window, cx),
        }
    }

    // ── Notifications ──────────────────────────────────────────────────────

    /// Linux: AdwToast
    pub fn toast(&self, text: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
        let text: SharedString = text.into();
        app_log!("[toast] {}", text);
        crate::widgets::notify(Notification::info(text), false, window, cx);
    }

    pub fn toast_error(&self, text: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
        let text: SharedString = text.into();
        app_log!("[toast] {}", text);
        crate::widgets::notify(Notification::error(text), true, window, cx);
    }

    // ── File dialogs ───────────────────────────────────────────────────────

    pub fn pick_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let exts: Vec<&str> = gsubtitler_core::utils::video_extensions();
        let dialog = rfd::AsyncFileDialog::new()
            .set_title("Open Video")
            .add_filter("Video files", &exts)
            .add_filter("All files", &["*"]);
        let dialog = match self.video_path.as_ref().and_then(|p| p.parent()) {
            Some(dir) => dialog.set_directory(dir),
            None => dialog,
        };
        cx.spawn_in(window, async move |this, cx| {
            if let Some(file) = dialog.pick_file().await {
                let _ = this.update_in(cx, |this, window, cx| this.load_video(file.path().to_path_buf(), window, cx));
            }
        })
        .detach();
    }

    pub fn pick_subtitle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = rfd::AsyncFileDialog::new()
            .set_title("Open Subtitle")
            .add_filter("Subtitle files", &["srt", "sub", "ass", "ssa", "vtt"])
            .add_filter("All files", &["*"]);
        let dir = self.sub_path.as_ref().or(self.video_path.as_ref()).and_then(|p| p.parent()).map(|p| p.to_path_buf());
        let dialog = match dir {
            Some(dir) => dialog.set_directory(dir),
            None => dialog,
        };
        cx.spawn_in(window, async move |this, cx| {
            if let Some(file) = dialog.pick_file().await {
                let _ = this.update_in(cx, |this, window, cx| {
                    this.load_subtitle(file.path().to_path_buf(), None, window, cx)
                });
            }
        })
        .detach();
    }

    // ── Theme ──────────────────────────────────────────────────────────────

    pub fn apply_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dark = wants_dark(window.appearance());
        if dark != self.dark {
            self.dark = dark;
            fluent::apply(dark, self.mica, 14., cx);
            cx.refresh_windows();
        }
        window_state::set_dark_frame(window, dark, cx);
    }

    /// Right panel width (fixed: does not depend on the left sidebar being open)
    pub fn subs_width(window: &Window) -> Pixels {
        let w = f32::from(window.viewport_size().width);
        px(((w - SIDEBAR_WIDTH) * SUBS_FRACTION).max(SUBS_MIN))
    }

    // ── Title bar ──────────────────────────────────────────────────────────

    fn render_title_bar(&self, f: &Fluent, subs_w: Pixels, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title: SharedString = self
            .video_path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "gSubtitler".into())
            .into();
        // Linux with server-side decorations: no buttons drawn in the bar
        let caption_w = if cfg!(target_os = "windows") || matches!(window.window_decorations(), Decorations::Client { .. }) {
            CAPTION_BUTTONS_W
        } else {
            px(0.)
        };
        // Bar = subtitle panel colour (it runs under the window buttons); the video
        // header has the video's colour, so each header continues its panel
        TitleBar::new()
            .pl_0()
            .bg(f.chrome)
            // Its transparent border would cut the darkening between the title and the tabs
            .border_b_0()
            .h(s(HEADER_HEIGHT))
            // Left sidebar header: Logs, Rename | gSubtitler | main menu
            .when(self.sidebar_open, |d| {
                d.child(
                    div()
                        .w(s(SIDEBAR_WIDTH))
                        .flex_none()
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(f.chrome)
                        .border_r_1()
                        .border_color(f.stroke)
                        .relative()
                        .child(sidebar_title_shade(f))
                        .child(div().text_base().font_weight(FontWeight::BOLD).child("gSubtitler"))
                        .child(
                            div()
                                .absolute()
                                .left(s(6.))
                                .top_0()
                                .bottom_0()
                                .flex()
                                .items_center()
                                .child(title_bar_button(
                                    "logs",
                                    icon::LOG,
                                    "Logs (Ctrl+L)",
                                    self.side.open == Some(side_panel::SidePanel::Logs),
                                    f,
                                    cx.listener(|this, _, window, cx| this.toggle_logs(window, cx)),
                                ))
                                .child(title_bar_button(
                                    "rename",
                                    icon::RENAME,
                                    "Rename Subtitle Files (Ctrl+Shift+R)",
                                    self.side.open == Some(side_panel::SidePanel::Rename),
                                    f,
                                    cx.listener(|this, _, window, cx| this.toggle_rename(window, cx)),
                                )),
                        )
                        .child(
                            div()
                                .absolute()
                                .right(s(6.))
                                .top_0()
                                .bottom_0()
                                .flex()
                                .items_center()
                                .child(self.main_menu(f, window, cx)),
                        ),
                )
            })
            // Video header: sidebar toggle, Open (recent videos) | title | spinner, stats
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .bg(f.layer)
                    .flex()
                    .items_center()
                    .px(s(6.))
                    .gap(s(2.))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .px(s(190.))
                            .child(div().truncate().text_base().font_weight(FontWeight::BOLD).child(title)),
                    )
                    .child(title_bar_button(
                        "toggle-sidebar",
                        icon::DOCK_LEFT,
                        "Toggle sidebar (F9)",
                        false,
                        f,
                        cx.listener(|this, _, _, cx| this.toggle_sidebar(cx)),
                    ))
                    .when(!self.sidebar_open, |d| d.child(self.main_menu(f, window, cx)))
                    .child(recent::recent_button("recent-videos", "Recent Videos", Anchor::TopLeft, &self.recent_videos))
                    .child(div().flex_1())
                    .child(self.render_analysis_indicator(f))
                    .child(title_bar_button(
                        "stats",
                        icon::STATS,
                        "Video stats (Shift+I)",
                        self.stats_on,
                        f,
                        cx.listener(|this, _, _, cx| this.toggle_stats(cx)),
                    )),
            )
            // Subtitle panel header: Open (recent subtitles), QC badge (window buttons follow)
            .child(
                div()
                    .w(subs_w - caption_w)
                    .flex_none()
                    .h_full()
                    .border_l_1()
                    .border_color(f.stroke)
                    .flex()
                    .items_center()
                    .gap(s(6.))
                    .pl(s(6.))
                    .child(recent::recent_button("recent-subtitles", "Recent Subtitles", Anchor::TopLeft, &self.recent_subtitles))
                    .child(div().flex_1())
                    .child(self.render_qc_badge(f, cx)),
            )
    }

    /// Spinner while the audio is analysed, a check mark when done (Linux header)
    fn render_analysis_indicator(&self, f: &Fluent) -> AnyElement {
        use widgets::Tip as _;
        match self.analysis {
            Analysis::Loading => div()
                .id("analysis-spinner")
                .px(s(8.))
                .tip("Analyzing audio…")
                .child(gpui_kit::component::spinner::Spinner::new().color(f.accent))
                .into_any_element(),
            Analysis::Done => div()
                .id("analysis-done")
                .px(s(8.))
                .tip("Audio analysis done")
                .child(glyph(icon::CHECK_MARK).text_color(f.success))
                .into_any_element(),
            Analysis::Idle => div().into_any_element(),
        }
    }

    /// Main menu (Linux: primary_menu, F10)
    fn main_menu(&self, f: &Fluent, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = self.focus.clone();
        let trigger = Button::new("main-menu").ghost().tooltip("Main Menu").child(glyph(icon::MENU));
        widgets::shadow_dropdown("main-menu-popup", Anchor::TopRight, trigger, f, window, cx, move |menu, _, _| {
            menu.min_w(px(280.))
                .action_context(focus.clone())
                .item(menu_item("Open Video…").action(Box::new(OpenVideo)))
                .item(menu_item("Open Subtitle…").action(Box::new(OpenSubtitle)))
                .separator()
                .item(menu_item("Save").action(Box::new(Save)))
                .item(menu_item("Save As…").action(Box::new(SaveAs)))
                .separator()
                .item(menu_item("Close Video").action(Box::new(CloseVideo)))
                .separator()
                .item(menu_item("Rename Subtitle Files…").action(Box::new(RenameSubtitles)))
                .item(menu_item("Logs").action(Box::new(ToggleLogs)))
                .separator()
                .item(menu_item("Settings").action(Box::new(Settings)))
                .separator()
                .item(menu_item("Keyboard Shortcuts").action(Box::new(ShowShortcuts)))
                .item(menu_item("About gSubtitler").action(Box::new(About)))
        })
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_open = !self.sidebar_open;
        cx.notify();
    }

    fn render_ctx_menu(&self, f: &Fluent, cx: &App) -> Option<AnyElement> {
        let m = self.ctx_menu.as_ref()?;
        Some(
            deferred(
                div().absolute().size_full().on_scroll(|_, _, cx| cx.stop_propagation()).child(
                    anchored()
                        .position(m.position)
                        .snap_to_window_with_margin(px(8.))
                        .child(div().rounded(widgets::menu_radius(cx)).shadow(widgets::menu_shadow(f)).child(m.menu.clone())),
                ),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    pub fn open_ctx_menu(
        &mut self,
        position: Point<Pixels>,
        build: impl Fn(
            gpui_kit::component::menu::PopupMenu,
            &mut Window,
            &mut Context<gpui_kit::component::menu::PopupMenu>,
        ) -> gpui_kit::component::menu::PopupMenu
        + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let menu = gpui_kit::component::menu::PopupMenu::build(window, cx, build);
        let focus = menu.focus_handle(cx);
        window.defer(cx, move |window, cx| focus.focus(window, cx));
        let sub = cx.subscribe(&menu, |this, menu, _: &DismissEvent, cx| {
            if this.ctx_menu.as_ref().is_some_and(|m| m.menu == menu) {
                this.ctx_menu = None;
                cx.notify();
            }
        });
        self.ctx_menu = Some(CtxMenu { menu, position, _sub: sub });
        cx.notify();
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let f = fluent(cx).clone();
        let settings = self.settings.clone();
        let page = match settings.clone() {
            Some(settings) => settings_ui::window_page(settings.into(), HEADER_HEIGHT, cx, Self::leave_settings, Self::close_settings),
            None => self.render_main(&f, window, cx),
        };
        div()
            .size_full()
            .track_focus(&self.focus)
            // Not while Settings is over the main window
            .when(settings.is_none(), |d| self.main_actions(d.key_context(PLAYER_CONTEXT), cx))
            .on_action(cx.listener(|this, _: &Settings, window, cx| this.open_settings(None, window, cx)))
            .on_action(cx.listener(|this, _: &ShowShortcuts, window, cx| this.open_settings(Some(settings::Page::Shortcuts), window, cx)))
            .on_action(cx.listener(|this, _: &About, window, cx| this.open_settings(Some(settings::Page::About), window, cx)))
            .on_action(cx.listener(|_, _: &Quit, window, cx| quit(window, cx)))
            .relative()
            // Settings: the navigation is a shade darker than the page next to it
            .child(mpv::background(if settings.is_some() { f.chrome } else { f.layer }, self.video.read(cx).video.hole.clone()))
            .font_family(fluent::ui_font())
            .text_color(f.text1)
            .child(page)
    }
}

impl AppView {
    fn main_actions(&self, d: Div, cx: &mut Context<Self>) -> Div {
        d.on_action(cx.listener(|this, _: &OpenVideo, window, cx| this.pick_video(window, cx)))
            .on_action(cx.listener(|this, _: &OpenSubtitle, window, cx| this.pick_subtitle(window, cx)))
            .on_action(cx.listener(|this, _: &Save, window, cx| this.save(window, cx)))
            .on_action(cx.listener(|this, _: &SaveAs, window, cx| this.open_save_as(window, cx)))
            .on_action(cx.listener(|this, _: &CloseVideo, window, cx| this.close_video(window, cx)))
            .on_action(cx.listener(|this, _: &RenameSubtitles, window, cx| this.toggle_rename(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleLogs, window, cx| this.toggle_logs(window, cx)))
            .on_action(cx.listener(|this, _: &ClosePanel, window, cx| this.close_side(window, cx)))
            .on_action(cx.listener(|this, _: &PlayPause, _, cx| this.toggle_playback(cx)))
            .on_action(cx.listener(|this, _: &SeekBack1, _, cx| this.seek_relative(-1., cx)))
            .on_action(cx.listener(|this, _: &SeekFwd1, _, cx| this.seek_relative(1., cx)))
            .on_action(cx.listener(|this, _: &SeekBack5, _, cx| this.seek_relative(-5., cx)))
            .on_action(cx.listener(|this, _: &SeekFwd5, _, cx| this.seek_relative(5., cx)))
            .on_action(cx.listener(|this, _: &SeekBack100, _, cx| this.seek_relative(-0.1, cx)))
            .on_action(cx.listener(|this, _: &SeekFwd100, _, cx| this.seek_relative(0.1, cx)))
            .on_action(cx.listener(|this, _: &ToggleStats, _, cx| this.toggle_stats(cx)))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| this.toggle_sidebar(cx)))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                // A subtitle and a video together: video first (loading it clears the subtitle)
                let mut paths: Vec<PathBuf> = paths.paths().to_vec();
                paths.sort_by_key(|p| gsubtitler_core::utils::is_subtitle_file(p));
                for p in paths {
                    this.open_path(p, window, cx);
                }
            }))
    }

    /// Everything but Settings
    fn render_main(&mut self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let subs_w = Self::subs_width(window);
        self.qc_reveal.sync(self.qc_filter_open);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_title_bar(f, subs_w, window, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(self.sidebar_open, |d| d.child(self.render_sidebar(f, window, cx)))
                    .child(self.render_center(f, window, cx))
                    .child(self.render_subtitle_panel(f, subs_w, window, cx)),
            )
            .when_some(self.render_side_panel(f, cx), |d, panel| d.child(panel))
            .when_some(self.render_ctx_menu(f, cx), |d, menu| d.child(menu))
    }
}

/// Minimize / maximize / close at the end of the title bar: gpui-component draws three
/// buttons as wide as its TITLE_BAR_HEIGHT (34 px, not scaled with the text size)
const CAPTION_BUTTONS_W: Pixels = px(3. * 34.);

/// Icon button in the title bar. Reacts on mouse down: in the Windows title bar the
/// release is taken by the window move loop, so on_click would not arrive.
pub fn title_bar_button(
    id: &'static str,
    ch: char,
    tooltip: &'static str,
    active: bool,
    f: &Fluent,
    on_press: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .on_mouse_down(MouseButton::Left, move |e, window, cx| {
            cx.stop_propagation();
            on_press(e, window, cx);
        })
        .child(Button::new(id).ghost().tooltip(tooltip).child(glyph(ch).when(active, |g| g.text_color(f.accent))))
}

/// GSUB_THEME=dark|light (testing) > Settings › Appearance > Windows
fn wants_dark(system: WindowAppearance) -> bool {
    match std::env::var("GSUB_THEME").as_deref() {
        Ok("dark") => return true,
        Ok("light") => return false,
        _ => {}
    }
    use gsubtitler_core::settings::ColorScheme;
    match SETTINGS.lock().map(|s| s.color_scheme.clone()) {
        Ok(ColorScheme::Dark) => true,
        Ok(ColorScheme::Light) => false,
        _ => fluent::is_dark(system),
    }
}

/// Window closes: size, running ffmpeg, temp files
fn on_close(window: &mut Window) {
    window_state::save(window.window_bounds());
    gsubtitler_core::waveform::kill_running_extraction();
    gsubtitler_core::waveform::cleanup_analysis_wavs();
    subs::cleanup_temp_files();
}

fn quit(window: &mut Window, cx: &mut App) {
    on_close(window);
    cx.quit();
}

fn main() {
    // Already running: send it the file and exit
    let messages = match single_instance::claim(&single_instance::message(std::env::args().nth(1))) {
        single_instance::Claim::Primary(rx) => rx,
        single_instance::Claim::Secondary => return,
    };
    let mut messages = Some(messages);

    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        cx.set_app_identity("io.github.m110s.gSubtitler", "gSubtitler");
        cx.bind_keys([
            KeyBinding::new("ctrl-o", OpenVideo, None),
            KeyBinding::new("ctrl-shift-o", OpenSubtitle, None),
            KeyBinding::new("ctrl-s", Save, None),
            KeyBinding::new("ctrl-shift-s", SaveAs, None),
            KeyBinding::new("ctrl-w", CloseVideo, None),
            KeyBinding::new("ctrl-shift-r", RenameSubtitles, None),
            KeyBinding::new("ctrl-l", ToggleLogs, None),
            KeyBinding::new("ctrl-,", Settings, None),
            KeyBinding::new("ctrl-?", ShowShortcuts, None),
            KeyBinding::new("ctrl-q", Quit, None),
            KeyBinding::new("f9", ToggleSidebar, None),
            KeyBinding::new("escape", ClosePanel, None),
            KeyBinding::new("space", PlayPause, Some(PLAYER_CONTEXT)),
            KeyBinding::new("left", SeekBack1, Some(PLAYER_CONTEXT)),
            KeyBinding::new("right", SeekFwd1, Some(PLAYER_CONTEXT)),
            KeyBinding::new("shift-left", SeekBack5, Some(PLAYER_CONTEXT)),
            KeyBinding::new("shift-right", SeekFwd5, Some(PLAYER_CONTEXT)),
            KeyBinding::new("ctrl-left", SeekBack100, Some(PLAYER_CONTEXT)),
            KeyBinding::new("ctrl-right", SeekFwd100, Some(PLAYER_CONTEXT)),
            KeyBinding::new("shift-i", ToggleStats, Some(PLAYER_CONTEXT)),
            KeyBinding::new("f2", EditSubtitle, Some(LIST_CONTEXT)),
            KeyBinding::new("delete", DeleteSubtitle, Some(LIST_CONTEXT)),
            KeyBinding::new("up", SelectPrev, Some(LIST_CONTEXT)),
            KeyBinding::new("down", SelectNext, Some(LIST_CONTEXT)),
        ]);
        settings_ui::bind_keys(cx);
        let dark = wants_dark(cx.window_appearance());
        let mica = fluent::mica_supported();
        fluent::apply(dark, mica, 14., cx);

        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let options = WindowOptions {
            window_bounds: Some(window_state::restore(cx)),
            window_min_size: Some(size(px(1280.), px(700.))),
            window_background: if mica {
                WindowBackgroundAppearance::MicaBackdrop
            } else if mpv::native_window() {
                // Transparent only where the video shows through (mpv's own window)
                WindowBackgroundAppearance::Transparent
            } else {
                WindowBackgroundAppearance::Opaque
            },
            ..TitleBar::window_options()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            // Alt+Tab and the taskbar
            window.set_window_title("gSubtitler");
            window_state::set_dark_frame(window, dark, cx);
            let messages = messages.take();
            cx.new(|cx| AppView::new(dark, mica, messages, window, cx))
        })
        .detach_and_log_err(cx);
    });
}
