//! Sidebar › Subs: search and download from Titlovi.com / OpenSubtitles
//! (Linux: osub_* / titlovi_* in window/mod.rs). The search runs on a background
//! thread; a ZIP from Titlovi goes through the picker (zip_picker.rs).

use crate::fluent::{Fluent, glyph, icon, s};
use crate::widgets::{ActionKind, Tip as _, action_button, card, text_input, toggle_group};
use crate::AppView;
use gpui_kit::component::{
    WindowExt as _,
    button::{Button, ButtonVariants as _},
    input::{InputEvent, InputState},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use gsubtitler_core::app_log;
use gsubtitler_core::opensubtitles::{self, SubtitleResult};
use gsubtitler_core::settings::SETTINGS;
use gsubtitler_core::titlovi::{self, TitloviResult};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub const SOURCE_OPENSUBTITLES: u8 = 0;
pub const SOURCE_TITLOVI: u8 = 1;
const IDLE_STATUS: &str = "Press Search button to get results.";

pub struct SearchState {
    /// 0 = OpenSubtitles, 1 = Titlovi.com (Linux default)
    pub source: u8,
    /// Title field (the video file name, editable with the pencil)
    pub query: String,
    pub editing: bool,
    pub input: Entity<InputState>,
    pub status: String,
    pub status_tip: Option<String>,
    pub osub: Vec<SubtitleResult>,
    pub titlovi: Vec<TitloviResult>,
    pub selected: Option<usize>,
    pub searching: bool,
    pub downloading: bool,
    /// OpenSubtitles hash of the current video
    pub hash: Option<String>,
    /// A newer video / search drops older results
    pub generation: u64,
}

impl SearchState {
    pub fn new(window: &mut Window, cx: &mut Context<AppView>) -> Self {
        Self {
            source: SOURCE_TITLOVI,
            query: String::new(),
            editing: false,
            input: cx.new(|cx| InputState::new(window, cx)),
            status: IDLE_STATUS.into(),
            status_tip: None,
            osub: Vec::new(),
            titlovi: Vec::new(),
            selected: None,
            searching: false,
            downloading: false,
            hash: None,
            generation: 0,
        }
    }

    fn result_count(&self) -> usize {
        if self.source == SOURCE_TITLOVI { self.titlovi.len() } else { self.osub.len() }
    }

    fn clear_results(&mut self) {
        self.osub.clear();
        self.titlovi.clear();
        self.selected = None;
        self.status = IDLE_STATUS.into();
        self.status_tip = None;
    }
}

/// "#33d17a" → color
fn hex(c: &str) -> Hsla {
    u32::from_str_radix(c.trim_start_matches('#'), 16).map(|v| rgb(v).into()).unwrap_or(gpui_kit::white())
}

fn video_stem(video: Option<&Path>) -> Option<String> {
    video.and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string())
}

/// Where a single downloaded subtitle goes: next to the video with its name
/// (film.mkv → film.srt), otherwise the temp folder with the original name
fn save_path_for(video: Option<&Path>, filename: &str) -> PathBuf {
    let ext = Path::new(filename).extension().and_then(|e| e.to_str()).unwrap_or("srt");
    match video {
        Some(vp) => {
            let dir = vp.parent().map(Path::to_path_buf).unwrap_or_else(std::env::temp_dir);
            dir.join(format!("{}.{}", video_stem(Some(vp)).unwrap_or_else(|| "subtitle".into()), ext))
        }
        None => std::env::temp_dir().join(filename),
    }
}

pub type WriteDone = Box<dyn FnOnce(&mut AppView, Option<Vec<PathBuf>>, &mut Window, &mut Context<AppView>)>;

impl AppView {
    pub fn subscribe_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.search.input.clone();
        let sub = cx.subscribe_in(&input, window, |this, _, e: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = e {
                this.commit_search_edit(window, cx);
            }
        });
        self._subscriptions.push(sub);
    }

    /// New video: the Title field gets its name, the hash is computed in the background
    pub fn search_on_video_loaded(&mut self, path: &Path, cx: &mut Context<Self>) {
        let name = video_stem(Some(path)).unwrap_or_default();
        self.search.query = name;
        self.search.editing = false;
        self.search.hash = None;
        self.search.generation += 1;
        let generation = self.search.generation;
        let path = path.to_string_lossy().to_string();
        cx.spawn(async move |this, cx| {
            let hash = cx.background_spawn(async move { opensubtitles::compute_hash(&path).ok() }).await;
            let _ = this.update(cx, |this, _| {
                if this.search.generation == generation {
                    if let Some(h) = &hash {
                        app_log!("[OpenSub] Video hash: {}", h);
                    }
                    this.search.hash = hash;
                }
            });
        })
        .detach();
    }

    fn toggle_search_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.editing {
            self.commit_search_edit(window, cx);
            return;
        }
        self.search.editing = true;
        let text = self.search.query.clone();
        self.search.input.update(cx, |state, cx| {
            state.set_value(text, window, cx);
            state.select_all(window, cx);
            state.focus(window, cx);
        });
        cx.notify();
    }

    fn commit_search_edit(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.search.editing {
            self.search.query = self.search.input.read(cx).value().trim().to_string();
            self.search.editing = false;
            cx.notify();
        }
    }

    fn current_query(&self, cx: &App) -> String {
        if self.search.editing {
            self.search.input.read(cx).value().trim().to_string()
        } else {
            self.search.query.clone()
        }
    }

    fn set_search_status(&mut self, text: impl Into<String>, tip: Option<String>) {
        self.search.status = text.into();
        self.search.status_tip = tip;
    }

    pub fn search_can_download(&self) -> bool {
        !self.search.downloading && self.search.selected.is_some_and(|i| i < self.search.result_count())
    }

    // ── Search ─────────────────────────────────────────────────────────────

    pub fn run_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_search_edit(window, cx);
        if self.search.source == SOURCE_TITLOVI {
            self.titlovi_search(window, cx);
        } else {
            self.osub_search(window, cx);
        }
        cx.notify();
    }

    fn osub_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (api_key, languages, by_title, group_by_lang) = {
            let s = SETTINGS.lock().unwrap();
            (
                s.opensubtitles_api_key.clone(),
                gsubtitler_core::catalog::opensubtitles_codes(&s.languages).join(","),
                s.opensub_filter_by_title,
                s.opensub_sort_by_lang,
            )
        };
        if api_key.is_empty() {
            self.toast("API key required. Register at opensubtitles.com → API consumers → Under dev", window, cx);
            self.set_search_status(
                "API key not set. Get one at opensubtitles.com, then add it in Settings › Search and download.",
                None,
            );
            return;
        }
        let query = self.current_query(cx);
        let moviehash = self.search.hash.clone().unwrap_or_default();
        if query.is_empty() && moviehash.is_empty() {
            self.toast("Enter a search query or load a video first", window, cx);
            return;
        }
        // Ranks subtitles of the same release source (WEB/HDTV/…) higher
        let video_name = self
            .video_path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| query.clone());
        let params = opensubtitles::SearchParams::from_input(&query, &moviehash, &languages);
        app_log!("[OpenSub] Search: {:?}", params);
        self.search.searching = true;
        self.search.generation += 1;
        let generation = self.search.generation;
        self.set_search_status("Searching…", None);
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    opensubtitles::search(&api_key, &params)
                        .map(|r| {
                            let mut r = opensubtitles::filter_results(r, &params, by_title);
                            opensubtitles::rank_results(&mut r, &params, &video_name, group_by_lang);
                            r
                        })
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.search.generation != generation {
                    return;
                }
                this.search.searching = false;
                match result {
                    Ok(results) => {
                        let exact = results.iter().filter(|r| r.hash_match).count();
                        let text = if exact > 0 {
                            format!("{} results found, {} made for this exact video file", results.len(), exact)
                        } else {
                            format!("{} results found", results.len())
                        };
                        this.set_search_status(text, None);
                        this.search.osub = results;
                        this.search.selected = None;
                    }
                    Err(e) => {
                        app_log!("[OpenSub] Search error: {}", e);
                        let text = format!("Error: {}", e);
                        this.set_search_status(text.clone(), Some(text));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn titlovi_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (username, password, languages) = {
            let s = SETTINGS.lock().unwrap();
            (
                s.titlovi_username.clone(),
                s.titlovi_password.clone(),
                gsubtitler_core::catalog::titlovi_names_for(&s.languages).join("|"),
            )
        };
        if username.is_empty() || password.is_empty() {
            self.toast("Titlovi.com username and password required — add them in Settings › Search and download", window, cx);
            self.set_search_status("Add Titlovi.com username and password in Settings › Search and download.", None);
            return;
        }
        let query = self.current_query(cx);
        if query.is_empty() {
            self.toast("Enter a search query or load a video first", window, cx);
            return;
        }
        // Titlovi.com has only a few languages (Serbian Latin/Cyrillic, Croatian, …)
        if languages.is_empty() {
            self.set_search_status(
                "Titlovi.com has none of your languages. Add Serbian, Croatian, Bosnian, Montenegrin, \
                 Slovenian, Macedonian or English in Settings › Languages.",
                None,
            );
            return;
        }
        let cleaned = titlovi::clean_query(&query);
        let (show_query, season, episode) = titlovi::parse_series(&cleaned);
        app_log!("[Titlovi] Cleaned query: {} (show={:?} S={:?} E={:?})", cleaned, show_query, season, episode);
        self.search.searching = true;
        self.search.generation += 1;
        let generation = self.search.generation;
        self.set_search_status("Searching Titlovi.com…", None);
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_spawn(async move { titlovi_query(cleaned, show_query, languages, season, episode) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.search.generation != generation {
                    return;
                }
                this.search.searching = false;
                match result {
                    Ok((mut results, warning)) => {
                        match &warning {
                            Some(w) => {
                                app_log!("[Titlovi] Part of the search failed: {}", w);
                                this.set_search_status(
                                    format!(
                                        "{} results found — part of the search failed, results may be incomplete",
                                        results.len()
                                    ),
                                    Some(w.clone()),
                                );
                            }
                            None => this.set_search_status(format!("{} results found", results.len()), None),
                        }
                        let ctx = season.zip(episode);
                        titlovi::sort_results(&mut results, ctx);
                        this.search.titlovi = results;
                        this.search.selected = None;
                    }
                    Err(e) => {
                        app_log!("[Titlovi] Search error: {}", e);
                        let text = format!("Error: {}", e);
                        this.set_search_status(text.clone(), Some(text));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ── Download ───────────────────────────────────────────────────────────

    pub fn search_download(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.search.selected else {
            self.toast("Select a subtitle first", window, cx);
            return;
        };
        if self.search.source == SOURCE_TITLOVI {
            let Some(sub) = self.search.titlovi.get(ix).cloned() else { return };
            self.titlovi_download(sub, window, cx);
        } else {
            let Some(sub) = self.search.osub.get(ix).cloned() else { return };
            self.osub_download(sub, window, cx);
        }
        cx.notify();
    }

    fn osub_download(&mut self, sub: SubtitleResult, window: &mut Window, cx: &mut Context<Self>) {
        let api_key = SETTINGS.lock().unwrap().opensubtitles_api_key.clone();
        if api_key.is_empty() {
            self.toast("API key required. Register at opensubtitles.com → API consumers → Under dev", window, cx);
            return;
        }
        self.search.downloading = true;
        self.set_search_status("Downloading…", None);
        let file_id = sub.file_id;
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_spawn(async move { opensubtitles::download(&api_key, file_id).map_err(|e| e.to_string()) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.search.downloading = false;
                match result {
                    Ok(opensubtitles::Downloaded { content, file_name, remaining }) => {
                        let left = remaining.map_or(String::new(), |n| format!(" ({n} downloads left today)"));
                        let path = save_path_for(this.video_path.as_deref(), &file_name);
                        this.write_downloaded(
                            vec![(path, content.into_bytes())],
                            Box::new(move |this, saved, window, cx| {
                                let status = match saved.as_deref() {
                                    None => {
                                        this.toast("Download not saved", window, cx);
                                        "Download not saved".to_string()
                                    }
                                    Some([]) => {
                                        this.toast_error("Failed to save subtitle file", window, cx);
                                        "Failed to save subtitle file".to_string()
                                    }
                                    Some([path, ..]) => {
                                        app_log!("[OpenSub] Downloaded: {} → {}", file_name, path.display());
                                        this.load_subtitle(path.clone(), None, window, cx);
                                        this.toast(format!("Loaded: {}", file_name), window, cx);
                                        format!("Downloaded: {}{}", file_name, left)
                                    }
                                };
                                this.set_search_status(status.clone(), Some(status));
                            }),
                            window,
                            cx,
                        );
                    }
                    Err(e) => {
                        app_log!("[OpenSub] Download error: {}", e);
                        let text = format!("Error: {}", e);
                        this.set_search_status(text.clone(), Some(text));
                        this.toast_error("Download failed", window, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn titlovi_download(&mut self, sub: TitloviResult, window: &mut Window, cx: &mut Context<Self>) {
        self.search.downloading = true;
        self.set_search_status("Downloading…", None);
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_spawn(async move { titlovi::download_zip(&sub).map_err(|e| e.to_string()) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.search.downloading = false;
                match result {
                    Ok(files) => {
                        this.set_search_status(IDLE_STATUS, None);
                        crate::zip_picker::open(this, files, window, cx);
                    }
                    Err(e) => {
                        app_log!("[Titlovi] Download error: {}", e);
                        this.set_search_status(format!("Error: {}", e), Some(e.clone()));
                        this.toast_error("Download failed", window, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// One subtitle out of a Titlovi download (no picker): saved next to the video
    pub fn titlovi_save_and_load_single(&mut self, filename: String, bytes: Vec<u8>, window: &mut Window, cx: &mut Context<Self>) {
        let path = save_path_for(self.video_path.as_deref(), &filename);
        self.write_downloaded(
            vec![(path, bytes)],
            Box::new(move |this, saved, window, cx| match saved.as_deref() {
                None => this.toast("Download not saved", window, cx),
                Some([path, ..]) => {
                    app_log!("[Titlovi] Saved single: {}", path.display());
                    this.load_subtitle(path.clone(), None, window, cx);
                    this.toast(format!("Loaded: {}", filename), window, cx);
                }
                Some([]) => this.toast_error("Failed to save subtitle file", window, cx),
            }),
            window,
            cx,
        );
    }

    /// Write downloaded subtitles, then `on_done(Some(written))`. Existing files are
    /// replaced, or — with Settings › Search and download › "Ask before replacing" — only
    /// after confirmation (Cancel → `on_done(None)`; with several existing files
    /// also "Skip Existing"). Write errors are logged and the path is left out.
    pub fn write_downloaded(
        &mut self,
        files: Vec<(PathBuf, Vec<u8>)>,
        on_done: WriteDone,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        fn write_all(files: &[(PathBuf, Vec<u8>)], skip_existing: bool) -> Vec<PathBuf> {
            let mut saved = Vec::new();
            for (path, bytes) in files {
                if skip_existing && path.exists() {
                    continue;
                }
                match gsubtitler_core::utils::write_atomic(path, bytes) {
                    Ok(_) => saved.push(path.clone()),
                    Err(e) => app_log!("[download] Failed to write {}: {}", path.display(), e),
                }
            }
            saved
        }

        let existing: Vec<String> = files
            .iter()
            .filter(|(p, _)| p.exists())
            .map(|(p, _)| p.file_name().unwrap_or_default().to_string_lossy().to_string())
            .collect();
        let ask = SETTINGS.lock().map(|s| s.download_ask_overwrite).unwrap_or(false);
        if existing.is_empty() || !ask {
            let saved = write_all(&files, false);
            on_done(self, Some(saved), window, cx);
            return;
        }

        let body = if existing.len() == 1 {
            format!("“{}” already exists. Replace it with the downloaded subtitle?", existing[0])
        } else {
            let mut list: Vec<String> = existing.iter().take(8).map(|n| format!("• {}", n)).collect();
            if existing.len() > 8 {
                list.push(format!("… and {} more", existing.len() - 8));
            }
            format!("{} files already exist:\n\n{}", existing.len(), list.join("\n"))
        };
        let can_skip = existing.len() > 1 && existing.len() < files.len();
        let files = Rc::new(files);
        let on_done = Rc::new(RefCell::new(Some(on_done)));
        let view = cx.entity().downgrade();
        // Each button closes the question, then finishes with its answer
        let answer = move |choice: Option<bool>| {
            let (files, on_done, view) = (files.clone(), on_done.clone(), view.clone());
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                window.close_dialog(cx);
                let Some(done) = on_done.borrow_mut().take() else { return };
                let saved = choice.map(|skip| write_all(&files, skip));
                let _ = view.update(cx, |this, cx| done(this, saved, window, cx));
            }
        };
        let (cancel, skip, replace) = (answer(None), answer(Some(true)), answer(Some(false)));
        let cancel = Rc::new(cancel);
        let skip = Rc::new(skip);
        let replace = Rc::new(replace);
        window.open_dialog(cx, move |dialog, _, cx| {
            let f = crate::fluent::fluent(cx).clone();
            let (cancel, skip, replace) = (cancel.clone(), skip.clone(), replace.clone());
            dialog
                .bg(f.chrome_solid)
                .title("Replace Existing Subtitle?")
                .w(px(460.))
                .overlay_closable(false)
                .close_button(false)
                .keyboard(false)
                .child(div().text_color(f.text2).children(body.lines().map(|l| div().min_h(s(18.)).child(l.to_string()))))
                .footer(
                    div()
                        .w_full()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(Button::new("replace-cancel").label("Cancel").min_w(px(96.)).on_click(move |e, w, cx| cancel(e, w, cx)))
                        .when(can_skip, |d| {
                            d.child(Button::new("replace-skip").label("Skip Existing").min_w(px(96.)).on_click(move |e, w, cx| skip(e, w, cx)))
                        })
                        .child(
                            Button::new("replace-ok")
                                .label("Replace")
                                .danger()
                                .min_w(px(96.))
                                .on_click(move |e, w, cx| replace(e, w, cx)),
                        ),
                )
        });
    }

    // ── UI ─────────────────────────────────────────────────────────────────

    pub fn render_search_tab(&self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let st = &self.search;
        let titlovi = st.source == SOURCE_TITLOVI;
        let view = cx.entity().downgrade();
        let busy = st.searching;
        let search_label = if busy {
            "Searching…"
        } else if titlovi {
            "Search Titlovi.com"
        } else {
            "Search OpenSubtitles"
        };
        let title_row = if st.editing {
            div()
                .flex()
                .items_center()
                .gap(s(6.))
                .child(div().flex_1().child(text_input(&st.input, f, window, cx)))
                .child(
                    Button::new("search-commit")
                        .ghost()
                        .child(glyph(icon::CHECK_MARK))
                        .tooltip("Confirm search query")
                        .on_click(cx.listener(|this, _, window, cx| this.toggle_search_edit(window, cx))),
                )
                .into_any_element()
        } else {
            card(f)
                .min_h(s(56.))
                .pl(s(14.))
                .pr(s(8.))
                .flex()
                .items_center()
                .gap(s(8.))
                .child(
                    div()
                        .id("search-title")
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .when(st.query.is_empty(), |d| d.text_color(f.text3))
                        .when(!st.query.is_empty(), |d| d.tip(st.query.clone()))
                        .child(if st.query.is_empty() { "No video loaded".to_string() } else { st.query.clone() }),
                )
                .child(
                    Button::new("search-edit")
                        .ghost()
                        .child(glyph(icon::EDIT).text_color(f.accent))
                        .tooltip("Edit search query")
                        .on_click(cx.listener(|this, _, window, cx| this.toggle_search_edit(window, cx))),
                )
                .into_any_element()
        };
        div()
            .size_full()
            .px(s(12.))
            .pt(s(12.))
            .pb(s(8.))
            .flex()
            .flex_col()
            .gap(s(10.))
            .child(toggle_group("search-source", f, &["Titlovi.com", "OpenSubtitles"], if titlovi { 0 } else { 1 }, move |ix, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    let source = if ix == 0 { SOURCE_TITLOVI } else { SOURCE_OPENSUBTITLES };
                    if this.search.source != source {
                        this.search.source = source;
                        this.search.generation += 1;
                        this.search.searching = false;
                        this.search.clear_results();
                    }
                    cx.notify();
                });
            }))
            .child(div().pt(s(4.)).font_weight(FontWeight::BOLD).child("Title"))
            .child(title_row)
            .child(
                action_button("search-run", f, ActionKind::Suggested, search_label, busy)
                    .w_full()
                    .when(!busy, |d| d.on_click(cx.listener(|this, _, window, cx| this.run_search(window, cx)))),
            )
            .child(
                div()
                    .id("search-status")
                    .text_sm()
                    .text_color(f.text2)
                    .when_some(st.status_tip.clone(), |d, t| d.tip(t))
                    .child(st.status.clone()),
            )
            .child(card(f).flex_1().min_h_0().overflow_hidden().child(self.render_search_results(f, cx)))
            .into_any_element()
    }

    fn render_search_results(&self, f: &Fluent, cx: &mut Context<Self>) -> AnyElement {
        let st = &self.search;
        if st.result_count() == 0 {
            let text = if st.source == SOURCE_TITLOVI {
                "Search Titlovi.com to find subtitles\nfor the current video"
            } else {
                "Search OpenSubtitles to find subtitles\nfor the current video"
            };
            return div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(f.text3)
                .children(text.lines().map(|l| div().child(l.to_string())))
                .into_any_element();
        }
        let rows: Vec<AnyElement> = if st.source == SOURCE_TITLOVI {
            st.titlovi.iter().enumerate().map(|(i, r)| self.titlovi_row(i, r, f, cx)).collect()
        } else {
            let video_source = self.video_path.as_deref().and_then(|p| opensubtitles::detect_source(&p.to_string_lossy()));
            st.osub.iter().enumerate().map(|(i, r)| self.osub_row(i, r, video_source, f, cx)).collect()
        };
        div().id("search-results").size_full().overflow_y_scroll().p(s(4.)).children(rows).into_any_element()
    }

    fn result_row(&self, ix: usize, title: String, parts: Vec<(String, Option<Hsla>, bool)>, tip: String, f: &Fluent, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.search.selected == Some(ix);
        let mut line = div().flex().flex_wrap().items_center().text_xs().text_color(f.text2);
        for (n, (text, color, bold)) in parts.into_iter().enumerate() {
            if n > 0 {
                line = line.child(div().px(s(4.)).child("·"));
            }
            line = line.child(
                div()
                    .when_some(color, |d, c| d.text_color(c))
                    .when(bold, |d| d.font_weight(FontWeight::BOLD).text_sm())
                    .child(text),
            );
        }
        div()
            .id(("search-row", ix))
            .px(s(10.))
            .py(s(8.))
            .rounded(px(6.))
            .cursor_pointer()
            .when(selected, |d| d.bg(f.subtle_pressed))
            .when(!selected, |d| d.hover(|d| d.bg(f.subtle_hover)))
            .tip(tip)
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                this.search.selected = Some(ix);
                if e.click_count() >= 2 {
                    this.search_download(window, cx);
                }
                cx.notify();
            }))
            .child(div().text_sm().line_clamp(2).child(title))
            .child(line)
            .into_any_element()
    }

    fn titlovi_row(&self, ix: usize, r: &TitloviResult, f: &Fluent, cx: &mut Context<Self>) -> AnyElement {
        let mut parts = Vec::new();
        if r.is_series_pack() {
            parts.push(("All seasons pack".to_string(), None, false));
        } else if r.season > 0 && r.episode > 0 {
            parts.push((format!("S{:02}E{:02}", r.season, r.episode), None, false));
        } else if r.is_season_pack() {
            parts.push((format!("Season {:02} pack", r.season), None, false));
        } else if r.year > 0 {
            parts.push((r.year.to_string(), None, false));
        }
        parts.push((r.language.clone(), titlovi::lang_color(&r.language, f.dark).map(hex), true));
        parts.push((format!("{} downloads", r.download_count), None, false));
        parts.push((format!("★ {:.1}", r.rating), None, false));
        self.result_row(ix, r.release.clone(), parts, r.release.clone(), f, cx)
    }

    fn osub_row(
        &self,
        ix: usize,
        sub: &SubtitleResult,
        video_source: Option<opensubtitles::Source>,
        f: &Fluent,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (green, orange) = if f.dark { (hex("#33d17a"), hex("#ffa348")) } else { (hex("#26a269"), hex("#c64600")) };
        // Release can be empty → file name → "Title S01E02"
        let title = if !sub.release.is_empty() {
            sub.release.clone()
        } else if !sub.file_name.is_empty() {
            sub.file_name.clone()
        } else {
            match (sub.season, sub.episode) {
                (Some(s), Some(e)) => format!("{} S{:02}E{:02}", sub.feature_title, s, e),
                _ => sub.feature_title.clone(),
            }
        };
        let mut parts = vec![
            (sub.language.to_uppercase(), opensubtitles::lang_color(&sub.language, f.dark).map(hex), true),
            (sub.format.to_uppercase(), None, false),
            (format!("{} downloads", sub.download_count), None, false),
        ];
        if sub.hash_match {
            parts.push(("✓ exact file".into(), Some(green), true));
        }
        let rel = if sub.release.is_empty() { &sub.file_name } else { &sub.release };
        let src = opensubtitles::detect_source(rel);
        if let Some(src) = src {
            let differs = video_source.is_some_and(|v| v != src);
            parts.push((src.label().to_string(), differs.then_some(orange), false));
        }
        if sub.hearing_impaired {
            parts.push(("HI".into(), None, false));
        }
        if sub.ai_translated || sub.machine_translated {
            parts.push(("AI translated".into(), Some(orange), false));
        }
        let mut tip = vec![title.clone()];
        if sub.hash_match {
            tip.push("Uploaded for this exact video file — timing should match.".into());
        }
        if let (Some(v), Some(src)) = (video_source, src) {
            if v != src {
                tip.push(format!(
                    "Made for a {} release, your video is {} — timing may differ (Auto sync can fix it).",
                    src.label(),
                    v.label()
                ));
            }
        }
        if sub.ai_translated || sub.machine_translated {
            tip.push("Machine (AI) translation.".into());
        }
        self.result_row(ix, title, parts, tip.join("\n"), f, cx)
    }
}

/// Titlovi search on a background thread. For S##E##: two queries — the whole
/// series (packs of all seasons) and season N (its pack and the episode; the API
/// ignores `episode`). Ok((results, warning)): warning = one query failed.
fn titlovi_query(
    cleaned: String,
    show_query: String,
    languages: String,
    season: Option<u32>,
    episode: Option<u32>,
) -> Result<(Vec<TitloviResult>, Option<String>), String> {
    let (Some(s), Some(e)) = (season, episode) else {
        let params = titlovi::SearchParams { query: cleaned, languages, season, episode };
        return titlovi::search(&params).map(|r| (r, None)).map_err(|e| e.to_string());
    };
    let (req_season, req_episode) = (s as i64, e as i64);
    let p_series = titlovi::SearchParams { query: show_query.clone(), languages: languages.clone(), season: None, episode: None };
    let p_pack = titlovi::SearchParams { query: show_query, languages, season, episode: None };
    let series_res = titlovi::search(&p_series);
    let season_res = titlovi::search(&p_pack);

    let mut merged: Vec<TitloviResult> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut had_any = false;
    let mut last_err: Option<String> = None;
    let groups: [(anyhow::Result<Vec<TitloviResult>>, Box<dyn Fn(&TitloviResult) -> bool>); 2] = [
        (series_res, Box::new(|r: &TitloviResult| r.is_series_pack())),
        (
            season_res,
            Box::new(move |r: &TitloviResult| r.season == req_season && (r.is_season_pack() || r.episode == req_episode)),
        ),
    ];
    for (res, keep) in groups {
        match res {
            Ok(items) => {
                had_any = true;
                for r in items {
                    if keep(&r) && seen.insert(r.id) {
                        merged.push(r);
                    }
                }
            }
            Err(e) => last_err = Some(e.to_string()),
        }
    }
    // series → season pack → episode (what the list shows with "Sort 1" off)
    merged.sort_by_key(|r| if r.is_series_pack() { 0 } else if r.is_season_pack() { 1 } else { 2 });
    if had_any { Ok((merged, last_err)) } else { Err(last_err.unwrap_or_default()) }
}
