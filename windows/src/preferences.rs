//! Preferences (Ctrl+,; Linux: preferences.rs + prefs_lists.rs, AdwPreferencesDialog).
//!
//! Same pages as on Linux: General / Video / Subtitle / Audio / Languages, groups
//! with a title and description, rows in a card. Every change is saved to
//! settings.json right away (gsubtitler_core::settings); mpv options are applied
//! to the running player. Linux-only rows (video sync, timing offset, seek
//! preview, rename folder) are left out: the Windows player times frames by the
//! audio clock and has no seek thumbnails yet.
//!
//! Languages and encodings: drag to reorder, ⋯ menu (Make Default / Move Up /
//! Move Down / Remove), "Add" opens a page searching the whole catalog (plus a
//! custom BCP 47 tag for languages).

use crate::fluent::{Fluent, fluent, glyph, glyph_sized, icon, s};
use crate::widgets::{card, dialog_tabs, dialog_title, group, menu_item, row, row_title, toggle_group};
use crate::AppView;
use gpui_kit::component::{
    Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent, InputState},
    menu::DropdownMenu as _,
    scroll::ScrollableElement as _,
    switch::Switch,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use gpui_kit::component::Disableable as _;
use gsubtitler_core::catalog::{self, CatalogKind};
use gsubtitler_core::settings::{AppSettings, ColorScheme, SETTINGS};
use std::rc::Rc;

const PAGES: [(char, &str); 5] = [
    (icon::SETTINGS, "General"),
    (icon::VIDEO, "Video"),
    (icon::CLOSED_CAPTION, "Subtitle"),
    (icon::VOLUME, "Audio"),
    (icon::GLOBE, "Languages"),
];
/// As on Linux (MAX_LIST_HEIGHT): ~5.5 rows, then it scrolls
const MAX_LIST_HEIGHT: f32 = 300.;
const ROW_HEIGHT: f32 = 55.;

#[cfg(windows)]
const HWDEC: &[(&str, &str)] = &[
    ("auto", "Auto (direct)"),
    ("d3d11va", "D3D11VA — any GPU (direct)"),
    ("nvdec", "NVDEC — NVIDIA (direct)"),
    ("auto-copy", "Auto (copy)"),
    ("d3d11va-copy", "D3D11VA — any GPU (copy)"),
    ("nvdec-copy", "NVDEC — NVIDIA (copy)"),
    ("no", "Off"),
];
#[cfg(not(windows))]
const HWDEC: &[(&str, &str)] = &[
    ("auto", "Auto (direct)"),
    ("vaapi", "VAAPI — AMD/Intel (direct)"),
    ("nvdec", "NVDEC — NVIDIA (direct)"),
    ("auto-copy", "Auto (copy)"),
    ("vaapi-copy", "VAAPI — AMD/Intel (copy)"),
    ("nvdec-copy", "NVDEC — NVIDIA (copy)"),
    ("no", "Off"),
];
const SCALE: &[(&str, &str)] = &[
    ("lanczos", "Lanczos (default, sharp)"),
    ("bilinear", "Bilinear (fast, soft)"),
    ("bicubic_fast", "Bicubic Fast (fast, balanced)"),
    ("spline16", "Spline16"),
    ("spline36", "Spline36 (higher quality)"),
    ("spline64", "Spline64 (highest spline)"),
    ("mitchell", "Mitchell (balanced)"),
    ("ewa_lanczos", "EWA Lanczos (high quality, slow)"),
    ("ewa_lanczossharp", "EWA Lanczos Sharp (sharpest, slow)"),
];
const BORDER_STYLES: &[(&str, &str)] =
    &[("outline-and-shadow", "Outline & Shadow"), ("opaque-box", "Opaque Box"), ("background-box", "Background Box")];
const FORMATS: &[(&str, &str)] = &[("srt", "SRT"), ("ass", "ASS"), ("ssa", "SSA"), ("vtt", "VTT"), ("sub", "SUB")];
const LINE_ENDINGS: &[(&str, &str)] = &[("LF", "LF (Unix/Linux)"), ("CRLF", "CRLF (Windows)"), ("CR", "CR (macOS classic)")];
const SORT1: &[(&str, &str)] = &[("season_pack", "Season pack first"), ("episode", "Individual episode/movie first")];
const SORT3: &[(&str, &str)] = &[("date", "Newest first"), ("rating", "Highest rating"), ("downloads", "Most downloads")];
const THEMES: [&str; 3] = ["Light", "Auto", "Dark"];

/// Text fields (saved on Enter or when the field loses focus)
#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    ApiKey,
    TitloviUser,
    TitloviPassword,
}

/// A list item being dragged
#[derive(Clone)]
struct DraggedItem {
    kind: CatalogKind,
    from: usize,
    label: SharedString,
}

struct DragPreview {
    label: SharedString,
}

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let f = fluent(cx).clone();
        div()
            .px(s(12.))
            .py(s(8.))
            .rounded(px(8.))
            .bg(f.card)
            .border_1()
            .border_color(f.stroke)
            .shadow_md()
            .font_family(crate::fluent::ui_font())
            .text_color(f.text1)
            .flex()
            .items_center()
            .gap(s(8.))
            .child(glyph(icon::GRIPPER).text_color(f.text2))
            .child(self.label.clone())
    }
}

/// "Add Language / Add Encoding" — a page with search (Linux: push_subpage)
struct AddPage {
    kind: CatalogKind,
    search: Entity<InputState>,
    active: Vec<String>,
    /// The catalog without the active items, by name
    candidates: Vec<String>,
    _subscription: Subscription,
}

pub struct PreferencesView {
    app: WeakEntity<AppView>,
    page: usize,
    add: Option<AddPage>,
    inputs: Vec<(Field, Entity<InputState>)>,
    fonts: Vec<String>,
    page_scroll: ScrollHandle,
    list_scrolls: [ScrollHandle; 2],
    add_scroll: ScrollHandle,
    scroll_list_end: Option<CatalogKind>,
    _subscriptions: Vec<Subscription>,
}

fn kind_ix(kind: CatalogKind) -> usize {
    match kind {
        CatalogKind::Language => 0,
        CatalogKind::SubtitleEncoding => 1,
    }
}

fn texts(kind: CatalogKind) -> (&'static str, &'static str, &'static str) {
    // (Add page title, search placeholder, noun)
    match kind {
        CatalogKind::SubtitleEncoding => ("Add Encoding", "Search encodings", "encoding"),
        CatalogKind::Language => ("Add Language", "Search languages or type a BCP 47 tag", "language"),
    }
}

fn settings() -> AppSettings {
    SETTINGS.lock().map(|s| s.clone()).unwrap_or_default()
}

impl PreferencesView {
    pub fn new(app: WeakEntity<AppView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let cfg = settings();
        let mut inputs = Vec::new();
        let mut subscriptions = Vec::new();
        for (field, value, masked) in [
            (Field::ApiKey, cfg.opensubtitles_api_key.clone(), false),
            (Field::TitloviUser, cfg.titlovi_username.clone(), false),
            (Field::TitloviPassword, cfg.titlovi_password.clone(), true),
        ] {
            let input = cx.new(|cx| InputState::new(window, cx).masked(masked).default_value(value));
            subscriptions.push(cx.subscribe_in(&input, window, move |this, _, e: &InputEvent, _, cx| match e {
                InputEvent::PressEnter { .. } | InputEvent::Blur => this.save_field(field, cx),
                _ => {}
            }));
            inputs.push((field, input));
        }
        let mut fonts = window.text_system().all_font_names();
        fonts.sort_unstable_by_key(|f| f.to_lowercase());
        fonts.dedup();
        fonts.retain(|f| !f.starts_with('.'));
        Self {
            app,
            page: 0,
            add: None,
            inputs,
            fonts,
            page_scroll: ScrollHandle::new(),
            list_scrolls: Default::default(),
            add_scroll: ScrollHandle::new(),
            scroll_list_end: None,
            _subscriptions: subscriptions,
        }
    }

    // ── Saving ───────────────────────────────────────────────────────────────

    fn set(&mut self, change: impl FnOnce(&mut AppSettings), cx: &mut Context<Self>) {
        if let Ok(mut s) = SETTINGS.lock() {
            change(&mut s);
            s.save();
        }
        cx.notify();
    }

    /// Save and set the mpv property on the running player
    fn set_mpv(&mut self, change: impl FnOnce(&mut AppSettings), prop: &'static str, value: String, cx: &mut Context<Self>) {
        self.set(change, cx);
        let _ = self.app.update(cx, |app, _| {
            if let Some(p) = &app.player {
                p.set_property_string(prop, &value);
            }
        });
    }

    fn save_field(&mut self, field: Field, cx: &mut Context<Self>) {
        let Some(value) = self.inputs.iter().find(|(f, _)| *f == field).map(|(_, i)| i.read(cx).value().trim().to_string()) else {
            return;
        };
        self.set(
            |s| match field {
                Field::ApiKey => s.opensubtitles_api_key = value,
                Field::TitloviUser | Field::TitloviPassword => {
                    if field == Field::TitloviUser {
                        s.titlovi_username = value;
                    } else {
                        s.titlovi_password = value;
                    }
                    // New credentials: log in again
                    s.titlovi_token.clear();
                    s.titlovi_token_expires = 0;
                }
            },
            cx,
        );
    }

    fn mutate(&mut self, kind: CatalogKind, change: impl FnOnce(&mut Vec<String>), cx: &mut Context<Self>) {
        let mut ids = kind.configured_ids();
        change(&mut ids);
        kind.save_ids(&ids);
        cx.notify();
    }

    // ── Add page ─────────────────────────────────────────────────────────────

    fn open_add(&mut self, kind: CatalogKind, window: &mut Window, cx: &mut Context<Self>) {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(texts(kind).1));
        let subscription = cx.subscribe_in(&search, window, |this, _, e: &InputEvent, window, cx| match e {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => {
                if let Some(id) = this.add_results(cx).into_iter().next() {
                    this.add_item(id, window, cx);
                }
            }
            _ => {}
        });
        let active = kind.configured_ids();
        let mut candidates: Vec<String> =
            kind.all_ids().into_iter().filter(|id| !active.iter().any(|a| a.eq_ignore_ascii_case(id))).collect();
        candidates.sort_by_key(|id| kind.row_title(id).to_lowercase());
        let focus = search.clone();
        window.defer(cx, move |window, cx| focus.update(cx, |input, cx| input.focus(window, cx)));
        self.add = Some(AddPage { kind, search, active, candidates, _subscription: subscription });
        cx.notify();
    }

    fn close_add(&mut self, cx: &mut Context<Self>) {
        self.add = None;
        cx.notify();
    }

    /// A custom BCP 47 tag (languages, not in the catalog) for the search text
    fn custom_tag(add: &AddPage, query: &str) -> Option<String> {
        if !add.kind.is_language() {
            return None;
        }
        catalog::canonicalize_tag(query)
            .filter(|t| catalog::find_language(t).is_none())
            .filter(|t| !add.active.iter().any(|a| a.eq_ignore_ascii_case(t)))
    }

    fn filtered(add: &AddPage, query: &str) -> Vec<String> {
        let words: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
        add.candidates
            .iter()
            .filter(|id| {
                let hay = add.kind.search_haystack(id);
                words.iter().all(|w| hay.contains(w.as_str()))
            })
            .cloned()
            .collect()
    }

    fn add_results(&self, cx: &App) -> Vec<String> {
        let Some(add) = &self.add else { return Vec::new() };
        let query = add.search.read(cx).value().to_string();
        Self::custom_tag(add, &query).into_iter().chain(Self::filtered(add, &query)).collect()
    }

    fn add_item(&mut self, id: String, _: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.add.as_ref().map(|a| a.kind) else { return };
        self.add = None;
        self.scroll_list_end = Some(kind);
        self.mutate(
            kind,
            |ids| {
                if !ids.iter().any(|x| x.eq_ignore_ascii_case(&id)) {
                    ids.push(id);
                }
            },
            cx,
        );
    }
}

impl Render for PreferencesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let f = fluent(cx).clone();
        let height = (f32::from(window.viewport_size().height) - 106.).max(364.);
        if let Some(kind) = self.scroll_list_end.take() {
            let handle = self.list_scrolls[kind_ix(kind)].clone();
            cx.on_next_frame(window, move |_, window, _| {
                handle.scroll_to_bottom();
                window.refresh();
            });
        }
        let content = if self.add.is_some() {
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(dialog_title("Preferences").mx(px(-16.)))
                .child(div().flex_1().min_h_0().child(self.render_add_page(&f, cx)))
                .into_any_element()
        } else {
            let this = cx.entity().downgrade();
            let page = match self.page {
                0 => self.general_page(&f, cx),
                1 => self.video_page(&f, cx),
                2 => self.subtitle_page(&f, window, cx),
                3 => self.audio_page(&f, cx),
                _ => self.languages_page(&f, cx),
            };
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(div().mx(px(-16.)).pb(s(16.)).child(dialog_tabs("prefs-pages", &f, "Preferences", &PAGES, self.page, move |ix, _, cx| {
                    this.update(cx, |this, cx| {
                        if this.page != ix {
                            this.page = ix;
                            this.page_scroll.set_offset(point(px(0.), px(0.)));
                        }
                        cx.notify();
                    })
                    .ok();
                })))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .mr(s(-12.))
                        .child(
                            div()
                                .id(("prefs-page", self.page))
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&self.page_scroll)
                                .child(div().flex().flex_col().gap(s(24.)).pb(s(12.)).pr(s(12.)).children(page)),
                        )
                        .vertical_scrollbar(&self.page_scroll),
                )
                .into_any_element()
        };
        div().h(px(height)).w_full().font_family(crate::fluent::ui_font()).child(content)
    }
}

// ── Pages ────────────────────────────────────────────────────────────────────

impl PreferencesView {
    fn general_page(&mut self, f: &Fluent, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let cfg = settings();
        let this = cx.entity().downgrade();
        let app = self.app.clone();
        let theme_ix = match cfg.color_scheme {
            ColorScheme::Light => 0,
            ColorScheme::Auto => 1,
            ColorScheme::Dark => 2,
        };
        let appearance = group(
            f,
            "Appearance",
            Some("Customize the look and feel"),
            None,
            vec![toggle_group("theme", f, &THEMES, theme_ix, move |ix, window, cx| {
                let scheme = [ColorScheme::Light, ColorScheme::Auto, ColorScheme::Dark][ix];
                let _ = this.update(cx, |this, cx| this.set(|s| s.color_scheme = scheme, cx));
                let _ = app.update(cx, |app, cx| app.apply_theme(window, cx));
            })
            .into_any_element()],
            false,
        );
        let interface = group(
            f,
            "Interface",
            Some("Application interface behavior"),
            None,
            vec![
                self.switch_row(
                    "draggable",
                    "Make video area draggable",
                    "Left-click and drag video to move window",
                    cfg.video_area_draggable,
                    |s, v| s.video_area_draggable = v,
                    f,
                    cx,
                ),
                self.switch_row(
                    "align-colors",
                    "Subtitle alignment colors",
                    "Show colored indicators in subtitle list after audio analysis",
                    cfg.show_subtitle_colors,
                    |s, v| s.show_subtitle_colors = v,
                    f,
                    cx,
                ),
                self.stepper_row(
                    "stats-font",
                    "Stats Font Size",
                    "Font size of the video stats overlay (requires restart)",
                    cfg.stats_font_size as f64,
                    (14., 26., 1.),
                    0,
                    |s, v| s.stats_font_size = v as u32,
                    None,
                    f,
                    cx,
                ),
                self.stepper_row(
                    "max-recent",
                    "Max Recent Files",
                    "Maximum number of entries kept in the recent files list",
                    cfg.max_recent_files as f64,
                    (5., 20., 1.),
                    0,
                    |s, v| s.max_recent_files = v as u32,
                    None,
                    f,
                    cx,
                ),
            ],
            true,
        );
        let chars_sub = format!("Lines exceeding this limit are flagged. Unfixable limit: {} chars", cfg.max_chars_per_line + 3);
        let qc = group(
            f,
            "Quality Check",
            None,
            None,
            vec![
                self.stepper_row(
                    "max-chars",
                    "Max chars per line",
                    &chars_sub,
                    cfg.max_chars_per_line as f64,
                    (39., 45., 1.),
                    0,
                    |s, v| s.max_chars_per_line = v as u32,
                    None,
                    f,
                    cx,
                ),
                self.stepper_row(
                    "min-dur",
                    "Min subtitle duration",
                    "Subtitles shorter than this are flagged (ms)",
                    cfg.min_subtitle_duration_ms as f64,
                    (1000., 1250., 50.),
                    0,
                    |s, v| s.min_subtitle_duration_ms = v as u32,
                    None,
                    f,
                    cx,
                ),
                self.stepper_row(
                    "max-dur",
                    "Max subtitle duration",
                    "Subtitles longer than this are flagged (ms)",
                    cfg.max_subtitle_duration_ms as f64,
                    (5000., 8000., 500.),
                    0,
                    |s, v| s.max_subtitle_duration_ms = v as u32,
                    None,
                    f,
                    cx,
                ),
            ],
            true,
        );
        vec![appearance.into_any_element(), interface.into_any_element(), qc.into_any_element()]
    }

    fn video_page(&mut self, f: &Fluent, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let cfg = settings();
        let decoding = group(
            f,
            "Decoding",
            Some("Video decoding and GPU acceleration"),
            None,
            vec![self.combo_row(
                "hwdec",
                "Hardware Decoding",
                "GPU video decoding (hwdec)",
                HWDEC,
                &cfg.hwdec,
                f,
                cx,
                |this, v, cx| { let c = v.clone(); this.set_mpv(move |s| s.hwdec = c, "hwdec", v, cx) },
            )],
            true,
        );
        let playback = group(
            f,
            "Playback",
            Some("Video playback and rendering quality"),
            None,
            vec![self.combo_row(
                "scale",
                "Upscale Algorithm",
                "Filter used to scale the video (scale)",
                SCALE,
                &cfg.scale,
                f,
                cx,
                |this, v, cx| { let c = v.clone(); this.set_mpv(move |s| s.scale = c, "scale", v, cx) },
            )],
            true,
        );
        vec![decoding.into_any_element(), playback.into_any_element()]
    }

    fn subtitle_page(&mut self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let cfg = settings();
        let font = group(
            f,
            "Font",
            Some("Subtitle font family and text style"),
            None,
            vec![
                self.font_row(&cfg.sub_font, f, cx),
                self.stepper_row(
                    "sub-size",
                    "Font Size",
                    "Subtitle text size in pixels (sub-font-size)",
                    cfg.sub_font_size as f64,
                    (8., 100., 1.),
                    0,
                    |s, v| s.sub_font_size = v as u32,
                    Some(("sub-font-size", |v| format!("{v:.0}"))),
                    f,
                    cx,
                ),
                self.stepper_row(
                    "sub-scale",
                    "Scale (%)",
                    "Subtitle scale factor, also for ASS/SSA (sub-scale)",
                    cfg.sub_scale as f64,
                    (50., 200., 5.),
                    0,
                    |s, v| s.sub_scale = v as u32,
                    Some(("sub-scale", |v| format!("{:.2}", v / 100.))),
                    f,
                    cx,
                ),
                self.mpv_switch_row(
                    "sub-bold",
                    "Bold",
                    "Force bold style on all subtitles (sub-bold)",
                    cfg.sub_bold,
                    |s, v| s.sub_bold = v,
                    "sub-bold",
                    f,
                    cx,
                ),
                self.mpv_switch_row(
                    "sub-italic",
                    "Italic",
                    "Force italic style on all subtitles (sub-italic)",
                    cfg.sub_italic,
                    |s, v| s.sub_italic = v,
                    "sub-italic",
                    f,
                    cx,
                ),
            ],
            true,
        );
        let style = group(
            f,
            "Style",
            Some("Subtitle border, shadow and position"),
            None,
            vec![
                self.combo_row(
                    "border-style",
                    "Border Style",
                    "How the text is set off from the video (sub-border-style)",
                    BORDER_STYLES,
                    &cfg.sub_border_style,
                    f,
                    cx,
                    |this, v, cx| { let c = v.clone(); this.set_mpv(move |s| s.sub_border_style = c, "sub-border-style", v, cx) },
                ),
                self.stepper_row(
                    "border-size",
                    "Border Size",
                    "Outline thickness around subtitle text (sub-border-size)",
                    cfg.sub_border_size,
                    (0., 10., 0.5),
                    1,
                    |s, v| s.sub_border_size = v,
                    Some(("sub-border-size", |v| v.to_string())),
                    f,
                    cx,
                ),
                self.stepper_row(
                    "shadow",
                    "Shadow Offset",
                    "Shadow distance for readability (sub-shadow-offset)",
                    cfg.sub_shadow_offset,
                    (0., 5., 0.1),
                    1,
                    |s, v| s.sub_shadow_offset = v,
                    Some(("sub-shadow-offset", |v| v.to_string())),
                    f,
                    cx,
                ),
                self.stepper_row(
                    "margin",
                    "Bottom Margin",
                    "Distance from bottom edge in pixels (sub-margin-y)",
                    cfg.sub_margin_y as f64,
                    (0., 100., 1.),
                    0,
                    |s, v| s.sub_margin_y = v as u32,
                    Some(("sub-margin-y", |v| format!("{v:.0}"))),
                    f,
                    cx,
                ),
            ],
            true,
        );
        // Encodings come from the Languages page
        let encodings: Vec<(String, String)> =
            cfg.subtitle_encodings.iter().map(|id| (id.clone(), catalog::encoding_label(id))).collect();
        let save_as = group(
            f,
            "Save As Defaults",
            Some("Default options shown in the Save As dialog"),
            None,
            vec![
                self.combo_row("save-fmt", "Format", "Subtitle file format", FORMATS, &cfg.save_as_format, f, cx, |this, v, cx| {
                    this.set(|s| s.save_as_format = v, cx)
                }),
                self.dynamic_combo_row(
                    "save-enc",
                    "Encoding",
                    "Choices come from Preferences › Languages",
                    encodings,
                    &cfg.save_as_encoding,
                    f,
                    cx,
                    |this, v, cx| this.set(|s| s.save_as_encoding = v, cx),
                ),
                self.combo_row(
                    "save-le",
                    "Line Ending",
                    "End of line characters",
                    LINE_ENDINGS,
                    &cfg.save_as_line_ending,
                    f,
                    cx,
                    |this, v, cx| this.set(|s| s.save_as_line_ending = v, cx),
                ),
            ],
            true,
        );
        let download = group(
            f,
            "Download",
            Some("Downloaded subtitles are saved next to the video with the video's name and loaded right away"),
            None,
            vec![self.switch_row(
                "ask-overwrite",
                "Ask before replacing existing subtitle",
                "When off, an existing subtitle with the same name is replaced automatically",
                cfg.download_ask_overwrite,
                |s, v| s.download_ask_overwrite = v,
                f,
                cx,
            )],
            true,
        );
        let osub = group(
            f,
            "OpenSubtitles",
            Some("API key for searching and downloading subtitles from opensubtitles.com"),
            None,
            vec![self.entry_row(Field::ApiKey, "API Key", f, window, cx)],
            true,
        );
        let osub_sort = group(
            f,
            "OpenSubtitles — Filtering & sorting",
            Some("Reduce noise from off-topic results and group by language"),
            None,
            vec![
                self.switch_row(
                    "osub-filter",
                    "Filter mismatched results",
                    "Drop subtitles whose title or year doesn't match the search (other episodes are always dropped)",
                    cfg.opensub_filter_by_title,
                    |s, v| s.opensub_filter_by_title = v,
                    f,
                    cx,
                ),
                self.switch_row(
                    "osub-lang",
                    "Group by language",
                    "In the order from Preferences › Languages; off = best match first regardless of language",
                    cfg.opensub_sort_by_lang,
                    |s, v| s.opensub_sort_by_lang = v,
                    f,
                    cx,
                ),
            ],
            true,
        );
        let titlovi = group(
            f,
            "Titlovi.com",
            Some("Username and password for titlovi.com subtitle search and download"),
            None,
            vec![
                self.entry_row(Field::TitloviUser, "Username", f, window, cx),
                self.entry_row(Field::TitloviPassword, "Password", f, window, cx),
            ],
            true,
        );
        let mut sort_rows = vec![self.switch_row(
            "sort1",
            "Group by type",
            "Season packs and individual files are grouped separately",
            cfg.titlovi_sort1_enabled,
            |s, v| s.titlovi_sort1_enabled = v,
            f,
            cx,
        )];
        if cfg.titlovi_sort1_enabled {
            sort_rows.push(self.combo_row("sort1-mode", "Show first", "Which type comes first", SORT1, &cfg.titlovi_sort1_mode, f, cx, |this, v, cx| {
                this.set(|s| s.titlovi_sort1_mode = v, cx)
            }));
        }
        sort_rows.push(self.switch_row(
            "sort2",
            "Group by language",
            "In the order from Preferences › Languages",
            cfg.titlovi_sort2_enabled,
            |s, v| s.titlovi_sort2_enabled = v,
            f,
            cx,
        ));
        sort_rows.push(self.switch_row(
            "sort3",
            "Sort within group",
            "Final tiebreaker after type and language groupings",
            cfg.titlovi_sort3_enabled,
            |s, v| s.titlovi_sort3_enabled = v,
            f,
            cx,
        ));
        if cfg.titlovi_sort3_enabled {
            sort_rows.push(self.combo_row("sort3-mode", "Sort by", "Order inside each group", SORT3, &cfg.titlovi_sort3_mode, f, cx, |this, v, cx| {
                this.set(|s| s.titlovi_sort3_mode = v, cx)
            }));
        }
        let titlovi_sort = group(
            f,
            "Titlovi.com — Result sorting",
            Some("Three priorities applied in order. Disable any to fall back to the next priority."),
            None,
            sort_rows,
            true,
        );
        vec![
            font.into_any_element(),
            style.into_any_element(),
            save_as.into_any_element(),
            download.into_any_element(),
            osub.into_any_element(),
            osub_sort.into_any_element(),
            titlovi.into_any_element(),
            titlovi_sort.into_any_element(),
        ]
    }

    fn audio_page(&mut self, f: &Fluent, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let cfg = settings();
        let detected = gsubtitler_core::settings::DETECTED_THREADS.load(std::sync::atomic::Ordering::Relaxed).max(1);
        let auto = cfg.vad_threads == 0;
        let auto_sub = if auto {
            format!("Using all {} detected threads", detected)
        } else {
            format!("Detected: {} threads", detected)
        };
        let mut rows = vec![row()
            .child(row_title(f, "Auto-detect threads", Some(&auto_sub)))
            .child(Switch::new("threads-auto").checked(auto).on_click(cx.listener(move |this, on: &bool, _, cx| {
                let on = *on;
                this.set(|s| s.vad_threads = if on { 0 } else { detected }, cx)
            })))
            .into_any_element()];
        if !auto {
            rows.push(self.stepper_row(
                "threads",
                "Thread count",
                "Number of threads for ffmpeg and RNNoise",
                cfg.vad_threads as f64,
                (1., 64., 1.),
                0,
                |s, v| s.vad_threads = v as u32,
                None,
                f,
                cx,
            ));
        }
        let threads = group(f, "Processing Threads", Some(&format!("Detected CPU threads: {}", detected)), None, rows, true);
        let vad = group(
            f,
            "Voice Activity Detection",
            Some("Silero VAD pipeline settings"),
            None,
            vec![self.switch_row(
                "rnnoise",
                "RNNoise denoising",
                "Denoise audio before Silero VAD — more accurate but ~2× slower",
                cfg.use_rnnoise,
                |s, v| s.use_rnnoise = v,
                f,
                cx,
            )],
            true,
        );
        vec![threads.into_any_element(), vad.into_any_element()]
    }

    fn languages_page(&mut self, f: &Fluent, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            self.list_group(
                CatalogKind::Language,
                "Languages",
                "Subtitles in these languages are searched on OpenSubtitles and Titlovi.com, and results are sorted \
                 in this order. Drag to reorder.",
                f,
                cx,
            ),
            self.list_group(
                CatalogKind::SubtitleEncoding,
                "Subtitle Encodings",
                "Offered for subtitle files. Detection chooses among them; the first one wins when it is not \
                 confident. Drag to reorder.",
                f,
                cx,
            ),
        ]
    }

    // ── Rows ─────────────────────────────────────────────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn switch_row(
        &self,
        id: &'static str,
        title: &str,
        subtitle: &str,
        on: bool,
        apply: fn(&mut AppSettings, bool),
        f: &Fluent,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        row()
            .child(row_title(f, title, Some(subtitle)))
            .child(Switch::new(id).checked(on).on_click(cx.listener(move |this, on: &bool, _, cx| this.set(|s| apply(s, *on), cx))))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn mpv_switch_row(
        &self,
        id: &'static str,
        title: &str,
        subtitle: &str,
        on: bool,
        apply: fn(&mut AppSettings, bool),
        prop: &'static str,
        f: &Fluent,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        row()
            .child(row_title(f, title, Some(subtitle)))
            .child(Switch::new(id).checked(on).on_click(cx.listener(move |this, on: &bool, _, cx| {
                let on = *on;
                this.set_mpv(|s| apply(s, on), prop, if on { "yes" } else { "no" }.into(), cx)
            })))
            .into_any_element()
    }

    /// Number with − / + (Linux: AdwSpinRow). `mpv`: property and value text
    #[allow(clippy::too_many_arguments)]
    fn stepper_row(
        &self,
        id: &'static str,
        title: &str,
        subtitle: &str,
        value: f64,
        (min, max, step): (f64, f64, f64),
        digits: usize,
        apply: fn(&mut AppSettings, f64),
        mpv: Option<(&'static str, fn(f64) -> String)>,
        f: &Fluent,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let change = move |delta: f64| {
            move |this: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                // Round to the step so 0.1 steps don't drift
                let v = (((value + delta) / step).round() * step).clamp(min, max);
                match mpv {
                    Some((prop, text)) => this.set_mpv(|s| apply(s, v), prop, text(v), cx),
                    None => this.set(|s| apply(s, v), cx),
                }
            }
        };
        row()
            .child(row_title(f, title, Some(subtitle)))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(s(4.))
                    .child(
                        Button::new(SharedString::from(format!("{id}-minus")))
                            .ghost()
                            .small()
                            .disabled(value <= min)
                            .child(glyph(icon::REMOVE))
                            .on_click(cx.listener(change(-step))),
                    )
                    .child(div().w(s(56.)).flex().justify_center().child(format!("{value:.digits$}")))
                    .child(
                        Button::new(SharedString::from(format!("{id}-plus")))
                            .ghost()
                            .small()
                            .disabled(value >= max)
                            .child(glyph(icon::ADD))
                            .on_click(cx.listener(change(step))),
                    ),
            )
            .into_any_element()
    }

    /// Choice from a fixed list (Adwaita ComboRow): value + arrow, menu
    #[allow(clippy::too_many_arguments)]
    fn combo_row(
        &self,
        id: &'static str,
        title: &str,
        subtitle: &str,
        options: &'static [(&'static str, &'static str)],
        current: &str,
        f: &Fluent,
        cx: &mut Context<Self>,
        on_pick: fn(&mut Self, String, &mut Context<Self>),
    ) -> AnyElement {
        let options = options.iter().map(|(v, l)| (v.to_string(), l.to_string())).collect();
        self.dynamic_combo_row(id, title, subtitle, options, current, f, cx, on_pick)
    }

    #[allow(clippy::too_many_arguments)]
    fn dynamic_combo_row(
        &self,
        id: &'static str,
        title: &str,
        subtitle: &str,
        options: Vec<(String, String)>,
        current: &str,
        f: &Fluent,
        cx: &mut Context<Self>,
        on_pick: fn(&mut Self, String, &mut Context<Self>),
    ) -> AnyElement {
        let view = cx.weak_entity();
        let current = current.to_string();
        let label = options
            .iter()
            .find(|(v, _)| v.eq_ignore_ascii_case(&current))
            .map(|(_, l)| l.clone())
            .unwrap_or_else(|| options.first().map(|(_, l)| l.clone()).unwrap_or_default());
        let options = Rc::new(options);
        row()
            .child(row_title(f, title, Some(subtitle)))
            .child(
                Button::new(id)
                    .ghost()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(s(8.))
                            .text_base()
                            .font_weight(FontWeight::NORMAL)
                            .child(label)
                            .child(glyph_sized(icon::CHEVRON_DOWN, 10.)),
                    )
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                        menu = menu.min_w(px(220.)).max_h(px(420.)).scrollable(true);
                        for (value, label) in options.iter() {
                            let view = view.clone();
                            let value = value.clone();
                            menu = menu.item(menu_item(label.clone()).checked(value.eq_ignore_ascii_case(&current)).on_click(
                                move |_, _, cx| {
                                    let value = value.clone();
                                    view.update(cx, |this, cx| on_pick(this, value, cx)).ok();
                                },
                            ));
                        }
                        menu
                    }),
            )
            .into_any_element()
    }

    fn font_row(&self, current: &str, f: &Fluent, cx: &mut Context<Self>) -> AnyElement {
        let mut fonts = self.fonts.clone();
        if !fonts.iter().any(|x| x == current) {
            fonts.insert(0, current.to_string());
        }
        let options = fonts.into_iter().map(|x| (x.clone(), x)).collect();
        self.dynamic_combo_row(
            "sub-font",
            "Font",
            "Font family for subtitle rendering (sub-font)",
            options,
            current,
            f,
            cx,
            |this, v, cx| { let c = v.clone(); this.set_mpv(move |s| s.sub_font = c, "sub-font", v, cx) },
        )
    }

    /// Text field (Linux: EntryRow / PasswordEntryRow with an apply button)
    fn entry_row(&self, field: Field, title: &str, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(input) = self.inputs.iter().find(|(x, _)| *x == field).map(|(_, i)| i.clone()) else {
            return div().into_any_element();
        };
        let focused = input.read(cx).focus_handle(cx).is_focused(window);
        row()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .py(s(4.))
                    .flex()
                    .flex_col()
                    .child(div().text_xs().text_color(if focused { f.accent } else { f.text2 }).child(title.to_string()))
                    .child(Input::new(&input).appearance(false).px_0().text_base()),
            )
            .into_any_element()
    }

    // ── Language / encoding lists ────────────────────────────────────────────

    fn list_group(&mut self, kind: CatalogKind, title: &str, description: &str, f: &Fluent, cx: &mut Context<Self>) -> AnyElement {
        let (_, _, noun) = texts(kind);
        let add = Button::new(SharedString::from(format!("add-{kind:?}")))
            .ghost()
            .tooltip(format!("Add {noun}"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(s(6.))
                    .child(glyph_sized(icon::ADD, 12.))
                    .child(div().font_weight(FontWeight::BOLD).child("Add")),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.open_add(kind, window, cx)));
        let list = self.render_list(kind, f, cx);
        group(f, title, Some(description), Some(add.into_any_element()), vec![list], false).into_any_element()
    }

    fn render_list(&self, kind: CatalogKind, f: &Fluent, cx: &mut Context<Self>) -> AnyElement {
        let ids = kind.configured_ids();
        let n = ids.len();
        let accent = f.accent;
        let rows = ids.into_iter().enumerate().map(|(i, id)| {
            let title: SharedString = kind.row_title(&id).into();
            let key = SharedString::from(format!("{kind:?}-{i}"));
            let dragged = DraggedItem { kind, from: i, label: title.clone() };
            row()
                .id(SharedString::from(format!("row-{key}")))
                .when(i > 0, |d| d.border_t_1().border_color(f.divider))
                .cursor_grab()
                .child(glyph(icon::GRIPPER).text_color(f.text2))
                .on_drag(dragged, |item, _, _, cx| {
                    let label = item.label.clone();
                    cx.new(|_| DragPreview { label })
                })
                .drag_over::<DraggedItem>(move |st, _, _, _| st.bg(accent.opacity(0.12)))
                .on_drop(cx.listener(move |this, item: &DraggedItem, _, cx| {
                    if item.kind == kind {
                        let from = item.from;
                        this.mutate(kind, |ids| move_item(ids, from, i), cx);
                    }
                }))
                .child(row_title(f, &title, Some(&id)))
                .when(i == 0, |d| d.child(default_badge(f)))
                .child(self.row_menu(kind, i, n, &key, cx))
        });
        let scroll = &self.list_scrolls[kind_ix(kind)];
        card(f)
            .overflow_hidden()
            .relative()
            .child(
                div()
                    .id(SharedString::from(format!("list-{kind:?}")))
                    .max_h(s(MAX_LIST_HEIGHT))
                    .overflow_y_scroll()
                    .track_scroll(scroll)
                    .children(rows),
            )
            .vertical_scrollbar(scroll)
            .into_any_element()
    }

    /// ⋯ menu of a row: Make Default / Move Up / Move Down / Remove
    fn row_menu(&self, kind: CatalogKind, i: usize, n: usize, key: &SharedString, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.weak_entity();
        let item = move |label: &'static str, disabled: bool, change: Rc<dyn Fn(&mut Vec<String>)>| {
            let view = view.clone();
            menu_item(label).disabled(disabled).on_click(move |_, _, cx| {
                let change = change.clone();
                view.update(cx, |this, cx| this.mutate(kind, |ids| change(ids), cx)).ok();
            })
        };
        Button::new(SharedString::from(format!("menu-{key}")))
            .ghost()
            .small()
            .tooltip("More")
            .child(glyph(icon::MORE))
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                menu.min_w(px(180.))
                    .item(item("Make Default", i == 0, Rc::new(move |ids| move_item(ids, i, 0))))
                    .item(item("Move Up", i == 0, Rc::new(move |ids| move_item(ids, i, i.saturating_sub(1)))))
                    .item(item("Move Down", i + 1 >= n, Rc::new(move |ids| move_item(ids, i, i + 1))))
                    .separator()
                    // The list always keeps one item (the default)
                    .item(item("Remove", n <= 1, Rc::new(move |ids| {
                        if ids.len() > 1 && i < ids.len() {
                            ids.remove(i);
                        }
                    })))
            })
    }

    fn render_add_page(&self, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        let add = self.add.as_ref().expect("add page");
        let kind = add.kind;
        let query = add.search.read(cx).value().to_string();
        let custom = Self::custom_tag(add, &query);
        let results = Self::filtered(add, &query);

        let result_row = |ix: usize, id: String, title: String, subtitle: String, custom: bool| {
            div()
                .id(("add-result", ix))
                .px(s(12.))
                .min_h(s(ROW_HEIGHT))
                .flex()
                .items_center()
                .gap(s(12.))
                .cursor_pointer()
                .hover(|st| st.bg(f.subtle_hover))
                .when(ix > 0, |d| d.border_t_1().border_color(f.divider))
                .when(custom, |d| d.child(glyph(icon::ADD).text_color(f.accent)))
                .child(row_title(f, &title, Some(&subtitle)))
                .on_click(cx.listener(move |this, _, window, cx| this.add_item(id.clone(), window, cx)))
        };

        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(tag) = custom {
            let name = catalog::language_name(&tag);
            rows.push(result_row(0, tag.clone(), format!("Use custom tag \u{201c}{tag}\u{201d}"), name, true).into_any_element());
        }
        for id in results {
            let ix = rows.len();
            rows.push(result_row(ix, id.clone(), kind.row_title(&id), id, false).into_any_element());
        }
        let no_results = match kind {
            CatalogKind::Language => "Try a different name or a BCP 47 tag",
            CatalogKind::SubtitleEncoding => "Try a different search",
        };

        let body = if rows.is_empty() {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(s(8.))
                .child(glyph_sized(icon::SEARCH, 40.).text_color(f.text3))
                .child(div().text_size(s(20.)).font_weight(FontWeight::BOLD).child("No Results"))
                .child(div().text_color(f.text2).child(no_results))
                .into_any_element()
        } else {
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .id("add-results")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.add_scroll)
                        .child(card(f).overflow_hidden().children(rows)),
                )
                .vertical_scrollbar(&self.add_scroll)
                .into_any_element()
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(s(12.))
            .child(
                div()
                    .relative()
                    .h(s(40.))
                    .flex()
                    .items_center()
                    .child(
                        Button::new("add-back")
                            .ghost()
                            .tooltip("Back")
                            .child(glyph(icon::BACK))
                            .on_click(cx.listener(|this, _, _, cx| this.close_add(cx))),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .font_weight(FontWeight::BOLD)
                            .child(texts(kind).0),
                    ),
            )
            .child(Input::new(&add.search).cleanable(true).prefix(glyph(icon::SEARCH).text_color(f.text2)))
            .child(body)
    }
}

fn move_item(ids: &mut Vec<String>, from: usize, to: usize) {
    if from < ids.len() && to < ids.len() && from != to {
        let item = ids.remove(from);
        ids.insert(to, item);
    }
}

/// "Default" badge on the first item (Linux: .default-badge)
fn default_badge(f: &Fluent) -> Div {
    div()
        .flex_none()
        .px(s(8.))
        .py(px(1.))
        .rounded_full()
        .bg(f.accent.opacity(0.15))
        .text_color(f.accent)
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .child("Default")
}

/// Open Preferences. `GSUB_PREFS` (testing) = first page index, "add" = Add Language
pub fn open(app: WeakEntity<AppView>, window: &mut Window, cx: &mut App) {
    let page = std::env::var("GSUB_PREFS").ok();
    let view = cx.new(|cx| {
        let mut view = PreferencesView::new(app.clone(), window, cx);
        match page.as_deref() {
            Some("add") => {
                view.page = 4;
                view.open_add(CatalogKind::Language, window, cx);
            }
            Some(p) => view.page = p.parse::<usize>().ok().filter(|&p| p < PAGES.len()).unwrap_or(0),
            None => {}
        }
        view
    });
    window.open_dialog(cx, move |dialog, _, cx| {
        let app = app.clone();
        dialog
            .bg(fluent(cx).chrome_solid)
            // The title is drawn by `dialog_tabs`, on the same surface as the tabs
            .pt(px(0.))
            .w(px(740.))
            // Enter belongs to the fields: it does not close the dialog
            .on_ok(|_, _, _| false)
            // Main window: encoding menu, languages label, QC limits
            .on_close(move |_, _, cx| {
                let _ = app.update(cx, |app, cx| app.on_preferences_closed(cx));
            })
            .content({
                let view = view.clone();
                move |content, _, _| content.child(view.clone())
            })
    });
}
