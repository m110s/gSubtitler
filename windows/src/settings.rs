//! Settings (Ctrl+,; Linux: preferences.rs + prefs_lists.rs): a page of the window with
//! navigation and search. Every change is saved to settings.json right away
//! (gsubtitler_core::settings); mpv options are applied to the running player. Linux-only
//! options (video sync, timing offset, seek preview, rename folder) are left out: the Windows
//! player times frames by the audio clock and has no seek thumbnails yet.

use crate::fluent::{Fluent, fluent, glyph, icon, s};
use crate::settings_ui::{
    AddRow, Card, ItemList, ListChange, NavItem, Pager, Picture, Section, Subpage, add_button, add_page, choice, pictures, stepper,
    switch,
};
use crate::widgets::text_input;
use crate::{AppView, about, shortcuts};
use gpui_kit::component::{
    WindowExt as _,
    input::{InputEvent, InputState},
};
use gpui_kit::*;
use gsubtitler_core::catalog::{self, CatalogKind};
use gsubtitler_core::settings::{AppSettings, ColorScheme, SETTINGS};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    General,
    Appearance,
    Video,
    SubtitleStyle,
    Saving,
    QualityCheck,
    Search,
    Audio,
    Languages,
    Shortcuts,
    About,
}

/// The navigation, in the order of `PAGES`
const PAGES: [Page; 11] = [
    Page::General,
    Page::Appearance,
    Page::Video,
    Page::SubtitleStyle,
    Page::Saving,
    Page::QualityCheck,
    Page::Search,
    Page::Audio,
    Page::Languages,
    Page::Shortcuts,
    Page::About,
];
const NAV: &[NavItem] = &[
    NavItem { icon: icon::SETTINGS, label: "General", separated: false },
    NavItem { icon: icon::COLOR, label: "Appearance", separated: false },
    NavItem { icon: icon::VIDEO, label: "Video", separated: false },
    NavItem { icon: icon::CLOSED_CAPTION, label: "Subtitles on the video", separated: false },
    NavItem { icon: icon::SAVE, label: "Saving", separated: false },
    NavItem { icon: icon::CHECK_MARK, label: "Quality check", separated: false },
    NavItem { icon: icon::DOWNLOAD, label: "Search and download", separated: false },
    NavItem { icon: icon::VOLUME, label: "Audio analysis", separated: false },
    NavItem { icon: icon::GLOBE, label: "Languages", separated: false },
    NavItem { icon: icon::KEYBOARD, label: "Keyboard shortcuts", separated: true },
    NavItem { icon: icon::INFO, label: "About", separated: false },
];

const THEMES: [(ColorScheme, Picture, &str); 3] = [
    (ColorScheme::Auto, Picture::System, "System"),
    (ColorScheme::Light, Picture::Light, "Light"),
    (ColorScheme::Dark, Picture::Dark, "Dark"),
];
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

/// Text fields (saved on Enter, when the field loses focus and when Settings closes)
#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    ApiKey,
    TitloviUser,
    TitloviPassword,
}

/// “Add language / Add encoding”: search through the whole catalog
struct Adding {
    kind: CatalogKind,
    search: Entity<InputState>,
    /// In the list when the page was opened
    active: Vec<String>,
    /// The catalog without those, by name
    candidates: Vec<String>,
    /// Where the page with the list was
    offset: Point<Pixels>,
    _subscription: Subscription,
}

pub struct SettingsView {
    app: WeakEntity<AppView>,
    pager: Pager,
    adding: Option<Adding>,
    fields: Vec<(Field, Entity<InputState>)>,
    fonts: Vec<String>,
    /// After Add: scroll to the new item at the end of the list
    added: Option<CatalogKind>,
    /// The video was playing when Settings opened: it goes on after
    resume: bool,
    _subscriptions: Vec<Subscription>,
}

/// Property of the running player and the text of its value
type Mpv = Option<(&'static str, fn(f64) -> String)>;

fn settings() -> AppSettings {
    SETTINGS.lock().map(|s| s.clone()).unwrap_or_default()
}

fn move_item(ids: &mut Vec<String>, from: usize, to: usize) {
    if from < ids.len() && to < ids.len() && from != to {
        let item = ids.remove(from);
        ids.insert(to, item);
    }
}

impl SettingsView {
    fn new(app: WeakEntity<AppView>, page: usize, resume: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let cfg = settings();
        let (pager, search) = Pager::new(page, window, cx);
        let mut subscriptions = vec![search];
        let mut fields = Vec::new();
        for (field, value, masked) in [
            (Field::ApiKey, cfg.opensubtitles_api_key, false),
            (Field::TitloviUser, cfg.titlovi_username, false),
            (Field::TitloviPassword, cfg.titlovi_password, true),
        ] {
            let input = cx.new(|cx| InputState::new(window, cx).masked(masked).default_value(value));
            subscriptions.push(cx.subscribe(&input, move |this, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.save_field(field, cx);
                }
            }));
            fields.push((field, input));
        }
        let mut fonts = window.text_system().all_font_names();
        fonts.sort_unstable_by_key(|f| f.to_lowercase());
        fonts.dedup();
        fonts.retain(|f| !f.starts_with('.'));
        if !fonts.contains(&cfg.sub_font) {
            fonts.insert(0, cfg.sub_font);
        }
        Self { app, pager, adding: None, fields, fonts, added: None, resume, _subscriptions: subscriptions }
    }

    fn show(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        let same = page == self.pager.page;
        self.pager.show(page, window, cx);
        if let Some(adding) = self.adding.take().filter(|_| same) {
            self.pager.scroll.set_offset(adding.offset);
        }
        cx.notify();
    }

    /// Esc: `true` when it was used to leave the search or the Add page
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        cx.notify();
        if self.pager.clear_search(window, cx) {
            return true;
        }
        let adding = self.adding.is_some();
        if adding {
            self.show(self.pager.page, window, cx);
        }
        adding
    }

    /// The page is closing: what was typed but not confirmed
    fn flush(&mut self, cx: &mut Context<Self>) {
        for field in [Field::ApiKey, Field::TitloviUser, Field::TitloviPassword] {
            self.save_field(field, cx);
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

    /// Save and set the property of the running player
    fn set_mpv(&mut self, change: impl FnOnce(&mut AppSettings), prop: &'static str, value: &str, cx: &mut Context<Self>) {
        self.set(change, cx);
        let _ = self.app.update(cx, |app, _| {
            if let Some(p) = &app.player {
                p.set_property_string(prop, value);
            }
        });
    }

    fn save_field(&mut self, field: Field, cx: &mut Context<Self>) {
        let Some((_, input)) = self.fields.iter().find(|(f, _)| *f == field) else { return };
        let value = input.read(cx).value().trim().to_string();
        let cfg = settings();
        let saved = match field {
            Field::ApiKey => cfg.opensubtitles_api_key,
            Field::TitloviUser => cfg.titlovi_username,
            Field::TitloviPassword => cfg.titlovi_password,
        };
        if saved == value {
            return;
        }
        self.set(
            |s| {
                match field {
                    Field::ApiKey => return s.opensubtitles_api_key = value,
                    Field::TitloviUser => s.titlovi_username = value,
                    Field::TitloviPassword => s.titlovi_password = value,
                }
                // New credentials: log in again
                s.titlovi_token.clear();
                s.titlovi_token_expires = 0;
            },
            cx,
        );
    }

    fn change_list(&mut self, kind: CatalogKind, change: impl FnOnce(&mut Vec<String>), cx: &mut Context<Self>) {
        let mut ids = kind.configured_ids();
        change(&mut ids);
        kind.save_ids(&ids);
        cx.notify();
    }

    // ── Adding to a list ─────────────────────────────────────────────────────

    fn open_add(&mut self, kind: CatalogKind, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = if kind.is_language() { "Search languages or type a BCP 47 tag" } else { "Search encodings" };
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subscription = cx.subscribe_in(&search, window, |this, _, e: &InputEvent, window, cx| match e {
            InputEvent::Change => cx.notify(),
            // Enter = the first result
            InputEvent::PressEnter { .. } => this.add_result(0, window, cx),
            _ => {}
        });
        self.pager.clear_search(window, cx);
        let active = kind.configured_ids();
        let mut candidates: Vec<String> =
            kind.all_ids().into_iter().filter(|id| !active.iter().any(|a| a.eq_ignore_ascii_case(id))).collect();
        candidates.sort_by_key(|id| kind.row_title(id).to_lowercase());
        let offset = self.pager.scroll.offset();
        self.pager.scroll.set_offset(point(px(0.), px(0.)));
        let focus = search.clone();
        window.defer(cx, move |window, cx| focus.update(cx, |input, cx| input.focus(window, cx)));
        self.adding = Some(Adding { kind, search, active, candidates, offset, _subscription: subscription });
        cx.notify();
    }

    /// Custom BCP 47 tag (if one was typed that is not in the catalog), then the catalog
    fn results(adding: &Adding, cx: &App) -> (Option<String>, Vec<String>) {
        let query = adding.search.read(cx).value().to_string();
        let kind = adding.kind;
        let custom = catalog::canonicalize_tag(&query)
            .filter(|_| kind.is_language())
            .filter(|t| catalog::find_language(t).is_none())
            .filter(|t| !adding.active.iter().any(|a| a.eq_ignore_ascii_case(t)));
        let words: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
        let found = adding.candidates.iter().filter(|id| {
            let text = kind.search_haystack(id);
            words.iter().all(|w| text.contains(w.as_str()))
        });
        (custom, found.cloned().collect())
    }

    fn add_result(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(adding) = &self.adding else { return };
        let kind = adding.kind;
        let (custom, found) = Self::results(adding, cx);
        let Some(id) = custom.into_iter().chain(found).nth(ix) else { return };
        self.show(self.pager.page, window, cx);
        self.added = Some(kind);
        self.change_list(
            kind,
            |ids| {
                if !ids.iter().any(|x| x.eq_ignore_ascii_case(&id)) {
                    ids.push(id);
                }
            },
            cx,
        );
    }

    fn add_subpage(&self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Option<Subpage> {
        let adding = self.adding.as_ref()?;
        let kind = adding.kind;
        let (custom, found) = Self::results(adding, cx);
        let custom = custom.map(|tag| AddRow {
            title: format!("Use custom tag “{tag}”").into(),
            detail: catalog::language_name(&tag).into(),
            custom: true,
        });
        let rows = custom
            .into_iter()
            .chain(found.into_iter().map(|id| AddRow { title: kind.row_title(&id).into(), detail: id.into(), custom: false }))
            .collect();
        let nothing = if kind.is_language() { "Try a different name or a BCP 47 tag" } else { "Try a different search" };
        let this = cx.entity().downgrade();
        let body = add_page(&adding.search, rows, nothing, f, window, cx, move |ix, window, cx| {
            this.update(cx, |this, cx| this.add_result(ix, window, cx)).ok();
        });
        Some(Subpage { title: if kind.is_language() { "Add language" } else { "Add encoding" }.into(), body })
    }

    // ── Controls ─────────────────────────────────────────────────────────────

    /// `prop`: property of the running player
    #[allow(clippy::too_many_arguments)]
    fn switch(
        &self,
        id: &'static str,
        on: bool,
        prop: Option<&'static str>,
        f: &Fluent,
        cx: &mut Context<Self>,
        apply: fn(&mut AppSettings, bool),
    ) -> Div {
        switch(id, on, true, f, cx.listener(move |this, on: &bool, _, cx| {
            let on = *on;
            match prop {
                Some(prop) => this.set_mpv(|s| apply(s, on), prop, if on { "yes" } else { "no" }, cx),
                None => this.set(|s| apply(s, on), cx),
            }
        }))
    }

    #[allow(clippy::too_many_arguments)]
    fn choice(
        &self,
        id: &'static str,
        options: Vec<(String, SharedString)>,
        current: &str,
        prop: Option<&'static str>,
        enabled: bool,
        f: &Fluent,
        window: &mut Window,
        cx: &mut Context<Self>,
        apply: fn(&mut AppSettings, String),
    ) -> AnyElement {
        let this = cx.entity().downgrade();
        let current = options.iter().position(|(v, _)| v.eq_ignore_ascii_case(current)).unwrap_or(0);
        let (values, labels): (Vec<String>, Vec<SharedString>) = options.into_iter().unzip();
        choice(id, labels, Some(current), "", enabled, f, window, cx, move |ix, _, cx| {
            let value = values[ix].clone();
            this.update(cx, |this, cx| match prop {
                Some(prop) => {
                    let text = value.clone();
                    this.set_mpv(|s| apply(s, value), prop, &text, cx)
                }
                None => this.set(|s| apply(s, value), cx),
            })
            .ok();
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn stepper(
        &self,
        id: &'static str,
        value: f64,
        text: String,
        (min, max, step): (f64, f64, f64),
        mpv: Mpv,
        cx: &mut Context<Self>,
        apply: fn(&mut AppSettings, f64),
    ) -> Div {
        let this = cx.entity().downgrade();
        stepper(id, text, (value > min, value < max), move |up, _, cx| {
            // Rounded to the step, so that steps of 0.1 don't drift
            let v = (((value + if up { step } else { -step }) / step).round() * step).clamp(min, max);
            this.update(cx, |this, cx| match mpv {
                Some((prop, text)) => this.set_mpv(|s| apply(s, v), prop, &text(v), cx),
                None => this.set(|s| apply(s, v), cx),
            })
            .ok();
        })
    }

    fn field(&self, field: Field, f: &Fluent, window: &Window, cx: &App) -> Div {
        let input = self.fields.iter().find(|(x, _)| *x == field).map(|(_, input)| text_input(input, f, window, cx));
        div().w(s(300.)).children(input)
    }
}

fn options(list: &[(&str, &'static str)]) -> Vec<(String, SharedString)> {
    list.iter().map(|(value, label)| (value.to_string(), (*label).into())).collect()
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let f = fluent(cx).clone();
        let cfg = settings();
        let subpage = self.add_subpage(&f, window, cx);
        let pager = self.pager.clone();
        let page = pager.render(
            NAV,
            subpage,
            None,
            &f,
            window,
            cx,
            |ix, window, cx| match PAGES[ix] {
                Page::General => self.general_page(&cfg, &f, cx),
                Page::Appearance => self.appearance_page(&cfg, &f, cx),
                Page::Video => self.video_page(&cfg, &f, window, cx),
                Page::SubtitleStyle => self.style_page(&cfg, &f, window, cx),
                Page::Saving => self.saving_page(&cfg, &f, window, cx),
                Page::QualityCheck => self.quality_page(&cfg, cx),
                Page::Search => self.search_page(&cfg, &f, window, cx),
                Page::Audio => self.audio_page(&cfg, &f, cx),
                Page::Languages => self.languages_page(&f, window, cx),
                Page::Shortcuts => shortcuts::sections(),
                Page::About => about::sections(&f),
            },
            Self::show,
        );
        self.added = None;
        page
    }
}

// ── Pages ────────────────────────────────────────────────────────────────────

impl SettingsView {
    fn general_page(&mut self, cfg: &AppSettings, f: &Fluent, cx: &mut Context<Self>) -> Vec<Section> {
        vec![Section::new(
            "",
            vec![
                Card::new(glyph(icon::VIDEO), "Move the window by the video")
                    .about("Drag the video with the left button")
                    .keywords("draggable area mouse")
                    .control(self.switch("draggable", cfg.video_area_draggable, None, f, cx, |s, v| s.video_area_draggable = v)),
                Card::new(glyph(icon::CLOCK), "Recent files")
                    .about("How many are kept in the lists of videos and subtitles")
                    .keywords("maximum history")
                    .control(self.stepper(
                        "max-recent",
                        cfg.max_recent_files as f64,
                        cfg.max_recent_files.to_string(),
                        (5., 20., 1.),
                        None,
                        cx,
                        |s, v| s.max_recent_files = v as u32,
                    )),
            ],
        )]
    }

    fn appearance_page(&mut self, cfg: &AppSettings, f: &Fluent, cx: &mut Context<Self>) -> Vec<Section> {
        let theme = THEMES.iter().position(|(scheme, ..)| *scheme == cfg.color_scheme).unwrap_or(0);
        let (this, app) = (cx.entity().downgrade(), self.app.clone());
        let themes = pictures("theme", &THEMES.map(|(_, picture, label)| (picture, label)), theme, f, move |ix, window, cx| {
            this.update(cx, |this, cx| this.set(|s| s.color_scheme = THEMES[ix].0, cx)).ok();
            app.update(cx, |app, cx| app.apply_theme(window, cx)).ok();
        });
        vec![Section::new(
            "",
            vec![
                Card::new(glyph(icon::COLOR), "Theme").about("System follows the mode set in Windows").keywords("dark light mode colors").below(themes),
                Card::new(glyph(icon::CLOSED_CAPTION), "Colors of alignment")
                    .about("After an audio analysis every subtitle in the list shows how well it matches the speech")
                    .keywords("indicators sync")
                    .control(self.switch("align-colors", cfg.show_subtitle_colors, None, f, cx, |s, v| s.show_subtitle_colors = v)),
                Card::new(glyph(icon::STATS), "Text size of the video statistics")
                    .about("Shift+I over the video. Applies after a restart")
                    .keywords("font stats overlay")
                    .control(self.stepper(
                        "stats-font",
                        cfg.stats_font_size as f64,
                        cfg.stats_font_size.to_string(),
                        (14., 26., 1.),
                        None,
                        cx,
                        |s, v| s.stats_font_size = v as u32,
                    )),
            ],
        )]
    }

    fn video_page(&mut self, cfg: &AppSettings, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        vec![Section::new(
            "",
            vec![
                Card::new(glyph(icon::VIDEO), "Hardware decoding")
                    .about("The graphics card decodes the video. Direct is the fastest; Copy or Off helps when the picture is wrong")
                    .keywords("hwdec gpu acceleration d3d11va nvdec")
                    .control(self.choice("hwdec", options(HWDEC), &cfg.hwdec, Some("hwdec"), true, f, window, cx, |s, v| s.hwdec = v)),
                Card::new(glyph(icon::PICTURE), "Scaling")
                    .about("How a video smaller than its place is enlarged. Finer filters need a faster graphics card")
                    .keywords("upscale algorithm filter quality lanczos spline bilinear")
                    .control(self.choice("scale", options(SCALE), &cfg.scale, Some("scale"), true, f, window, cx, |s, v| s.scale = v)),
            ],
        )]
    }

    fn style_page(&mut self, cfg: &AppSettings, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        let fonts = self.fonts.iter().map(|x| (x.clone(), x.clone().into())).collect();
        vec![
            Section::new(
                "Text",
                vec![
                    Card::new(glyph(icon::EDIT), "Font")
                        .keywords("family sub-font typeface")
                        .control(self.choice("sub-font", fonts, &cfg.sub_font, Some("sub-font"), true, f, window, cx, |s, v| s.sub_font = v))
                        .sub(Card::plain("Bold").keywords("sub-bold").control(self.switch(
                            "sub-bold",
                            cfg.sub_bold,
                            Some("sub-bold"),
                            f,
                            cx,
                            |s, v| s.sub_bold = v,
                        )))
                        .sub(Card::plain("Italic").keywords("sub-italic").control(self.switch(
                            "sub-italic",
                            cfg.sub_italic,
                            Some("sub-italic"),
                            f,
                            cx,
                            |s, v| s.sub_italic = v,
                        ))),
                    Card::new(glyph(icon::VIEW_ALL), "Size")
                        .keywords("font sub-font-size")
                        .control(self.stepper(
                            "sub-size",
                            cfg.sub_font_size as f64,
                            cfg.sub_font_size.to_string(),
                            (8., 100., 1.),
                            Some(("sub-font-size", |v| format!("{v:.0}"))),
                            cx,
                            |s, v| s.sub_font_size = v as u32,
                        ))
                        .sub(Card::plain("Scale").about("Also for ASS / SSA subtitles, which have sizes of their own").keywords("sub-scale").control(
                            self.stepper(
                                "sub-scale",
                                cfg.sub_scale as f64,
                                format!("{} %", cfg.sub_scale),
                                (50., 200., 5.),
                                Some(("sub-scale", |v| format!("{:.2}", v / 100.))),
                                cx,
                                |s, v| s.sub_scale = v as u32,
                            ),
                        )),
                ],
            ),
            Section::new(
                "Edge and place",
                vec![
                    Card::new(glyph(icon::CLOSED_CAPTION), "Border")
                        .about("What sets the text off from the video")
                        .keywords("outline style box background sub-border-style")
                        .control(self.choice(
                            "border-style",
                            options(BORDER_STYLES),
                            &cfg.sub_border_style,
                            Some("sub-border-style"),
                            true,
                            f,
                            window,
                            cx,
                            |s, v| s.sub_border_style = v,
                        ))
                        .sub(Card::plain("Thickness").keywords("size outline sub-border-size").control(self.stepper(
                            "border-size",
                            cfg.sub_border_size,
                            format!("{:.1}", cfg.sub_border_size),
                            (0., 10., 0.5),
                            Some(("sub-border-size", |v| v.to_string())),
                            cx,
                            |s, v| s.sub_border_size = v,
                        )))
                        .sub(Card::plain("Shadow").keywords("offset sub-shadow-offset").control(self.stepper(
                            "shadow",
                            cfg.sub_shadow_offset,
                            format!("{:.1}", cfg.sub_shadow_offset),
                            (0., 5., 0.1),
                            Some(("sub-shadow-offset", |v| v.to_string())),
                            cx,
                            |s, v| s.sub_shadow_offset = v,
                        ))),
                    Card::new(glyph(icon::UP), "Distance from the bottom")
                        .keywords("margin position sub-margin-y")
                        .control(self.stepper(
                            "margin",
                            cfg.sub_margin_y as f64,
                            cfg.sub_margin_y.to_string(),
                            (0., 100., 1.),
                            Some(("sub-margin-y", |v| format!("{v:.0}"))),
                            cx,
                            |s, v| s.sub_margin_y = v as u32,
                        )),
                ],
            ),
        ]
    }

    fn saving_page(&mut self, cfg: &AppSettings, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        let encodings = cfg.subtitle_encodings.iter().map(|id| (id.clone(), catalog::encoding_label(id).into())).collect();
        vec![Section::new(
            "Offered first in Save As",
            vec![
                Card::new(glyph(icon::DOCUMENT), "Format")
                    .keywords("srt ass ssa vtt sub file type default")
                    .control(self.choice("save-fmt", options(FORMATS), &cfg.save_as_format, None, true, f, window, cx, |s, v| s.save_as_format = v)),
                Card::new(glyph(icon::CODE), "Encoding")
                    .about("The list is on the Languages page")
                    .keywords("utf-8 windows-1250 charset default")
                    .control(self.choice("save-enc", encodings, &cfg.save_as_encoding, None, true, f, window, cx, |s, v| s.save_as_encoding = v)),
                Card::new(glyph(icon::EDIT), "Line ending").keywords("crlf lf cr newline default").control(self.choice(
                    "save-le",
                    options(LINE_ENDINGS),
                    &cfg.save_as_line_ending,
                    None,
                    true,
                    f,
                    window,
                    cx,
                    |s, v| s.save_as_line_ending = v,
                )),
            ],
        )]
    }

    fn quality_page(&mut self, cfg: &AppSettings, cx: &mut Context<Self>) -> Vec<Section> {
        vec![Section::new(
            "A subtitle is marked when",
            vec![
                Card::new(glyph(icon::EDIT), "A line is longer than")
                    .about(format!("Lines that the automatic fix leaves at up to {} are accepted", cfg.max_chars_per_line + 3))
                    .keywords("max chars characters per line qc limit")
                    .control(self.stepper(
                        "max-chars",
                        cfg.max_chars_per_line as f64,
                        format!("{} chars", cfg.max_chars_per_line),
                        (39., 45., 1.),
                        None,
                        cx,
                        |s, v| s.max_chars_per_line = v as u32,
                    )),
                Card::new(glyph(icon::CLOCK), "It is on the screen shorter than")
                    .keywords("min subtitle duration qc limit ms")
                    .control(self.stepper(
                        "min-dur",
                        cfg.min_subtitle_duration_ms as f64,
                        format!("{:.2} s", cfg.min_subtitle_duration_ms as f64 / 1000.),
                        (1000., 1250., 50.),
                        None,
                        cx,
                        |s, v| s.min_subtitle_duration_ms = v as u32,
                    )),
                Card::new(glyph(icon::CLOCK), "It is on the screen longer than")
                    .keywords("max subtitle duration qc limit ms")
                    .control(self.stepper(
                        "max-dur",
                        cfg.max_subtitle_duration_ms as f64,
                        format!("{:.1} s", cfg.max_subtitle_duration_ms as f64 / 1000.),
                        (5000., 8000., 500.),
                        None,
                        cx,
                        |s, v| s.max_subtitle_duration_ms = v as u32,
                    )),
            ],
        )]
    }

    fn search_page(&mut self, cfg: &AppSettings, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        vec![
            Section::new(
                "Download",
                vec![
                    Card::new(glyph(icon::DOWNLOAD), "Ask before replacing a subtitle")
                        .about("It is saved next to the video, with its name. Off: one that is already there is replaced")
                        .keywords("overwrite existing")
                        .control(self.switch("ask-overwrite", cfg.download_ask_overwrite, None, f, cx, |s, v| s.download_ask_overwrite = v)),
                ],
            ),
            Section::new(
                "Titlovi.com",
                vec![
                    Card::new(glyph(icon::CONTACT), "User name").about("Of your account on titlovi.com").keywords("login account").control(
                        self.field(Field::TitloviUser, f, window, cx),
                    ),
                    Card::new(glyph(icon::LOCK), "Password").keywords("login account").control(self.field(Field::TitloviPassword, f, window, cx)),
                    Card::new(glyph(icon::SORT), "Group by type")
                        .about("Season packs apart from single episodes and movies")
                        .keywords("sort order results")
                        .control(self.switch("sort1", cfg.titlovi_sort1_enabled, None, f, cx, |s, v| s.titlovi_sort1_enabled = v))
                        .sub(Card::plain("Order").keywords("season pack episode").enabled(cfg.titlovi_sort1_enabled).control(self.choice(
                            "sort1-mode",
                            options(SORT1),
                            &cfg.titlovi_sort1_mode,
                            None,
                            cfg.titlovi_sort1_enabled,
                            f,
                            window,
                            cx,
                            |s, v| s.titlovi_sort1_mode = v,
                        ))),
                    Card::new(glyph(icon::GLOBE), "Group by language")
                        .about("In the order of the Languages page")
                        .keywords("sort results")
                        .control(self.switch("sort2", cfg.titlovi_sort2_enabled, None, f, cx, |s, v| s.titlovi_sort2_enabled = v)),
                    Card::new(glyph(icon::SORT), "Sort inside a group")
                        .keywords("order results")
                        .control(self.switch("sort3", cfg.titlovi_sort3_enabled, None, f, cx, |s, v| s.titlovi_sort3_enabled = v))
                        .sub(Card::plain("Order").keywords("newest rating downloads").enabled(cfg.titlovi_sort3_enabled).control(self.choice(
                            "sort3-mode",
                            options(SORT3),
                            &cfg.titlovi_sort3_mode,
                            None,
                            cfg.titlovi_sort3_enabled,
                            f,
                            window,
                            cx,
                            |s, v| s.titlovi_sort3_mode = v,
                        ))),
                ],
            ),
            Section::new(
                "OpenSubtitles.com",
                vec![
                    Card::new(glyph(icon::LOCK), "API key")
                        .about("Get one in your profile on opensubtitles.com")
                        .keywords("login account")
                        .control(self.field(Field::ApiKey, f, window, cx)),
                    Card::new(glyph(icon::FILTER), "Hide results that don't match")
                        .about("Those with another title or year than the search; other episodes are always hidden")
                        .keywords("filter mismatched")
                        .control(self.switch("osub-filter", cfg.opensub_filter_by_title, None, f, cx, |s, v| s.opensub_filter_by_title = v)),
                    Card::new(glyph(icon::GLOBE), "Group by language")
                        .about("In the order of the Languages page. Off: the best match first, in any language")
                        .keywords("sort results")
                        .control(self.switch("osub-lang", cfg.opensub_sort_by_lang, None, f, cx, |s, v| s.opensub_sort_by_lang = v)),
                ],
            ),
        ]
    }

    fn audio_page(&mut self, cfg: &AppSettings, f: &Fluent, cx: &mut Context<Self>) -> Vec<Section> {
        let detected = gsubtitler_core::settings::DETECTED_THREADS.load(std::sync::atomic::Ordering::Relaxed).max(1);
        let all = cfg.vad_threads == 0;
        let threads = if all { detected } else { cfg.vad_threads };
        let auto = switch("threads-auto", all, true, f, cx.listener(move |this, on: &bool, _, cx| {
            let threads = if *on { 0 } else { detected };
            this.set(|s| s.vad_threads = threads, cx)
        }));
        let count = if all {
            div().px(s(12.)).child(threads.to_string())
        } else {
            self.stepper("threads", threads as f64, threads.to_string(), (1., 64., 1.), None, cx, |s, v| s.vad_threads = v as u32)
        };
        vec![Section::new(
            "Finding speech for the synchronization",
            vec![
                Card::new(glyph(icon::SPEED_MEDIUM), "Use the whole processor")
                    .about(format!("This one has {detected} threads"))
                    .keywords("cpu auto-detect threads vad speed")
                    .control(auto)
                    .sub(Card::plain("Threads").enabled(!all).keywords("count number").control(count)),
                Card::new(glyph(icon::VOLUME), "Remove noise first")
                    .about("Finds speech more precisely, but takes about twice as long")
                    .keywords("rnnoise denoise silero vad voice activity")
                    .control(self.switch("rnnoise", cfg.use_rnnoise, None, f, cx, |s, v| s.use_rnnoise = v)),
            ],
        )]
    }

    fn languages_page(&mut self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        vec![Section::new(
            "",
            vec![
                self.list_card(CatalogKind::Language, f, window, cx),
                self.list_card(CatalogKind::SubtitleEncoding, f, window, cx),
            ],
        )]
    }

    fn list_card(&mut self, kind: CatalogKind, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Card {
        let (ch, title, about, id, add_id) = match kind {
            CatalogKind::Language => (
                icon::GLOBE,
                "Languages",
                "Subtitles in these languages are searched for; results are in this order. Drag to reorder",
                "languages",
                "add-language",
            ),
            CatalogKind::SubtitleEncoding => (
                icon::CODE,
                "Subtitle encodings",
                "Detection chooses among them; the first one when it is not certain. Drag to reorder",
                "encodings",
                "add-encoding",
            ),
        };
        let list = ItemList {
            id,
            rows: kind.configured_ids().into_iter().map(|id| (kind.row_title(&id).into(), id.into())).collect(),
            ordered: true,
            min_len: 1,
            empty: "",
            reveal: (self.added == Some(kind)).then(|| self.pager.scroll.clone()),
        };
        let this = cx.entity().downgrade();
        let list = list.render(f, window, cx, move |change, _, cx| {
            this.update(cx, |this, cx| {
                this.change_list(
                    kind,
                    |ids| match change {
                        ListChange::Move { from, to } => move_item(ids, from, to),
                        ListChange::Remove(ix) if ix < ids.len() => drop(ids.remove(ix)),
                        ListChange::Remove(_) => {}
                    },
                    cx,
                )
            })
            .ok();
        });
        Card::new(glyph(ch), title)
            .about(about)
            .keywords("list order default charset")
            .control(add_button(add_id).on_click(cx.listener(move |this, _, window, cx| this.open_add(kind, window, cx))))
            .full(list)
    }
}

// ── In the main window ───────────────────────────────────────────────────────

impl AppView {
    /// `None`: Ctrl+, — opens it, or closes it when it is open
    pub fn open_settings(&mut self, page: Option<Page>, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        match (&self.settings, page) {
            (Some(_), None) => return self.close_settings(window, cx),
            (Some(settings), Some(page)) => settings.clone().update(cx, |s, cx| s.show(page as usize, window, cx)),
            (None, page) => {
                self.ctx_menu = None;
                self.close_side(window, cx);
                // The video is out of sight
                let playing = self.has_video && self.player.as_ref().is_some_and(|p| !p.is_paused());
                if playing {
                    self.toggle_playback(cx);
                }
                self.video.update(cx, |v, _| v.video.cover());
                let app = cx.weak_entity();
                self.settings = Some(cx.new(|cx| SettingsView::new(app, page.unwrap_or(Page::General) as usize, playing, window, cx)));
            }
        }
        cx.notify();
    }

    pub fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(settings) = self.settings.take() else { return };
        let resume = settings.update(cx, |s, cx| {
            s.flush(cx);
            s.resume
        });
        if resume && self.player.as_ref().is_some_and(|p| p.is_paused()) {
            self.toggle_playback(cx);
        }
        // The limits may be different now
        self.run_qc();
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Esc
    pub fn leave_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(settings) = self.settings.clone() else { return };
        if !settings.update(cx, |s, cx| s.back(window, cx)) {
            self.close_settings(window, cx);
        }
    }

    /// GSUB_PREFS=<page number>|add (screenshots, testing)
    pub fn open_settings_page(&mut self, page: &str, window: &mut Window, cx: &mut Context<Self>) {
        let number = page.parse::<usize>().ok().filter(|&p| p < PAGES.len());
        let page = if page == "add" { Page::Languages } else { PAGES[number.unwrap_or(0)] };
        self.open_settings(Some(page), window, cx);
        if let Some(settings) = self.settings.clone().filter(|_| number.is_none()) {
            settings.update(cx, |s, cx| s.open_add(CatalogKind::Language, window, cx));
        }
    }
}
