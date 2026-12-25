//! "ZIP Contents" picker for a Titlovi.com download (Linux: show_zip_picker_dialog):
//! a flat list with checkboxes, or a tree per season (+ "Other files") for a pack of
//! several seasons, a variant chooser (latin / cyrillic / utf8), the target folder
//! and Extract. Every file in the archive has a row.

use crate::fluent::{fluent, glyph, icon, s};
use crate::widgets::{Tip as _, card, toggle_group};
use crate::AppView;
use gpui_kit::component::{
    WindowExt as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use gsubtitler_core::titlovi::{self, ZipContents, ZipEntry};
use std::path::PathBuf;

struct Group {
    title: String,
    indices: Vec<usize>,
    expanded: bool,
}

pub struct ZipPicker {
    app: WeakEntity<AppView>,
    entries: Vec<ZipEntry>,
    /// Some = multi-season tree
    groups: Option<Vec<Group>>,
    variants: Vec<String>,
    variant: Option<usize>,
    folder: PathBuf,
    video_stem: Option<String>,
    /// MultiEncoding: the first selected file gets the video's name
    rename_first: bool,
    /// Season pack: extracted, nothing is loaded
    season_pack: bool,
}

/// Titlovi download → load a single file, or show the picker
pub fn open(app: &mut AppView, files: Vec<(String, Vec<u8>)>, window: &mut Window, cx: &mut Context<AppView>) {
    let (kind, mut entries) = titlovi::analyze_zip_entries(files);
    if kind == ZipContents::Single {
        if let Some(e) = entries.into_iter().next() {
            app.titlovi_save_and_load_single(e.filename, e.bytes, window, cx);
        }
        return;
    }
    let folder = app
        .video_path
        .as_deref()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(std::env::temp_dir);
    let video_stem = app.video_path.as_deref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string());
    let mut variants: Vec<String> = Vec::new();
    for e in &entries {
        if !e.variant.is_empty() && !variants.contains(&e.variant) {
            variants.push(e.variant.clone());
        }
    }
    if variants.len() < 2 {
        variants.clear();
    }
    // Preferred season from the Title field ("Show S03E05" → 3)
    let preferred = titlovi::parse_series(&titlovi::clean_query(&app.search.query)).1;
    let groups = titlovi::group_by_season(&entries).map(|g| {
        let target = preferred.filter(|s| g.seasons.contains_key(s)).or_else(|| g.seasons.keys().next().copied());
        let plural = |n: usize| if n == 1 { "" } else { "s" };
        let mut groups: Vec<Group> = g
            .seasons
            .iter()
            .map(|(s, idxs)| Group {
                title: format!("Season {:02} ({} subtitle{})", s, idxs.len(), plural(idxs.len())),
                indices: idxs.clone(),
                expanded: Some(*s) == target,
            })
            .collect();
        if !g.other.is_empty() {
            groups.push(Group { title: format!("Other files ({})", g.other.len()), indices: g.other.clone(), expanded: false });
        }
        groups
    });
    // A multi-season pack: only the preferred season starts selected
    if let Some(groups) = &groups {
        for g in groups {
            for &i in &g.indices {
                entries[i].selected = g.expanded;
            }
        }
    }
    let variant = if variants.is_empty() {
        None
    } else {
        // Variant of the pre-selected files (latin > utf8 > cyrillic is chosen by analyze)
        entries.iter().find(|e| e.selected && !e.variant.is_empty()).and_then(|e| variants.iter().position(|v| *v == e.variant)).or(Some(0))
    };
    let app_weak = cx.entity().downgrade();
    let picker = cx.new(|_| ZipPicker {
        app: app_weak,
        entries,
        groups,
        variants,
        variant,
        folder,
        video_stem,
        rename_first: kind == ZipContents::MultiEncoding,
        season_pack: matches!(kind, ZipContents::SeasonPack | ZipContents::SeasonPackMultiEncoding),
    });
    window.open_dialog(cx, move |dialog, _, cx| {
        let f = fluent(cx).clone();
        let p = picker.clone();
        dialog
            .bg(f.chrome_solid)
            .title("ZIP Contents")
            .w(px(520.))
            .overlay_closable(false)
            .child(picker.clone())
            .footer(
                div()
                    .w_full()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(Button::new("zip-cancel").label("Cancel").min_w(px(96.)).on_click(|_, window, cx| window.close_dialog(cx)))
                    .child(
                        Button::new("zip-extract")
                            .label("Extract")
                            .primary()
                            .min_w(px(96.))
                            .on_click(move |_, window, cx| p.update(cx, |this, cx| this.extract(window, cx))),
                    ),
            )
    });
}

impl ZipPicker {
    fn set_variant(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.variant = Some(ix);
        let v = self.variants[ix].clone();
        for e in &mut self.entries {
            e.selected = e.variant == v;
        }
        cx.notify();
    }

    fn toggle_group(&mut self, g: usize, on: bool, cx: &mut Context<Self>) {
        if let Some(groups) = &self.groups {
            for &i in &groups[g].indices {
                self.entries[i].selected = on;
            }
        }
        cx.notify();
    }

    fn change_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = rfd::AsyncFileDialog::new().set_title("Choose folder").set_directory(&self.folder);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(dir) = dialog.pick_folder().await {
                let _ = this.update(cx, |this, cx| {
                    this.folder = dir.path().to_path_buf();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn extract(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected: Vec<&ZipEntry> = self.entries.iter().filter(|e| e.selected).collect();
        if selected.is_empty() {
            return;
        }
        let files: Vec<(PathBuf, Vec<u8>)> = selected
            .iter()
            .enumerate()
            .map(|(idx, e)| {
                let name = match &self.video_stem {
                    Some(stem) if self.rename_first && idx == 0 => {
                        let ext = std::path::Path::new(&e.filename).extension().and_then(|x| x.to_str()).unwrap_or("srt");
                        format!("{stem}.{ext}")
                    }
                    _ => e.filename.clone(),
                };
                (self.folder.join(name), e.bytes.clone())
            })
            .collect();
        let season_pack = self.season_pack;
        let _ = self.app.update(cx, |app, cx| {
            app.write_downloaded(
                files,
                Box::new(move |app, saved, window, cx| {
                    // Cancelled → the picker stays open so the selection can be changed
                    let Some(saved) = saved else { return };
                    window.close_dialog(cx);
                    match saved.first() {
                        Some(path) if !season_pack => {
                            let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
                            app.load_subtitle(path.clone(), None, window, cx);
                            if saved.len() > 1 {
                                app.toast(format!("Extracted {} subtitles, loaded: {}", saved.len(), name), window, cx);
                            } else {
                                app.toast(format!("Loaded: {}", name), window, cx);
                            }
                        }
                        _ => {
                            app.toast(format!("Extracted {} subtitles to folder", saved.len()), window, cx);
                            app.search.status = format!("Extracted {} subtitles", saved.len());
                            app.search.status_tip = None;
                        }
                    }
                    cx.notify();
                }),
                window,
                cx,
            );
        });
    }

    fn file_row(&self, i: usize, indent: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let f = fluent(cx).clone();
        let e = &self.entries[i];
        div()
            .id(("zip-file", i))
            .px(s(12.))
            .when(indent, |d| d.pl(s(40.)))
            .py(s(8.))
            .flex()
            .items_center()
            .gap(s(12.))
            .border_t_1()
            .border_color(f.divider)
            .child(Checkbox::new(("zip-check", i)).checked(e.selected).on_click(cx.listener(move |this, on: &bool, _, cx| {
                this.entries[i].selected = *on;
                cx.notify();
            })))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().truncate().child(e.filename.clone()))
                    .when(!e.episode_key.is_empty(), |d| d.child(div().text_xs().text_color(f.text2).child(e.episode_key.clone()))),
            )
    }
}

impl Render for ZipPicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let f = fluent(cx).clone();
        let mut rows: Vec<AnyElement> = Vec::new();
        match &self.groups {
            Some(groups) => {
                for (g, group) in groups.iter().enumerate() {
                    let all = group.indices.iter().all(|&i| self.entries[i].selected);
                    let expanded = group.expanded;
                    rows.push(
                        div()
                            .id(("zip-group", g))
                            .px(s(12.))
                            .py(s(10.))
                            .flex()
                            .items_center()
                            .gap(s(12.))
                            .when(g > 0, |d| d.border_t_1().border_color(f.divider))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(groups) = &mut this.groups {
                                    groups[g].expanded = !groups[g].expanded;
                                }
                                cx.notify();
                            }))
                            .child(
                                div().id(("zip-group-check-wrap", g)).tip("Select all in season").child(
                                    Checkbox::new(("zip-group-check", g))
                                        .checked(all)
                                        .on_click(cx.listener(move |this, on: &bool, _, cx| this.toggle_group(g, *on, cx))),
                                ),
                            )
                            .child(div().flex_1().child(group.title.clone()))
                            .child(glyph(if expanded { icon::CHEVRON_UP } else { icon::CHEVRON_DOWN }).text_color(f.text2))
                            .into_any_element(),
                    );
                    if expanded {
                        for &i in &group.indices {
                            rows.push(self.file_row(i, true, cx).into_any_element());
                        }
                    }
                }
            }
            None => {
                for i in 0..self.entries.len() {
                    rows.push(self.file_row(i, false, cx).into_any_element());
                }
            }
        }
        let view = cx.entity().downgrade();
        let folder = self.folder.clone();
        div()
            .flex()
            .flex_col()
            .gap(s(12.))
            .when(!self.variants.is_empty(), |d| {
                let labels: Vec<&str> = self.variants.iter().map(String::as_str).collect();
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(s(12.))
                        .child(div().flex_none().child("Encoding variant:"))
                        .child(toggle_group("zip-variant", &f, &labels, self.variant.unwrap_or(usize::MAX), move |ix, _, cx| {
                            let _ = view.update(cx, |this, cx| this.set_variant(ix, cx));
                        })),
                )
            })
            .child(card(&f).h(px(320.)).overflow_hidden().child(div().id("zip-list").size_full().overflow_y_scroll().children(rows)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(s(8.))
                    .child(
                        div()
                            .id("zip-folder")
                            .flex_1()
                            .min_w_0()
                            .h(s(32.))
                            .px(s(8.))
                            .rounded(px(4.))
                            .flex()
                            .items_center()
                            .gap(s(8.))
                            .cursor_pointer()
                            .hover(|d| d.bg(f.subtle_hover))
                            .tip(folder.to_string_lossy().to_string())
                            .on_click(move |_, _, _| crate::shell::open_folder(&folder))
                            .child(glyph(icon::FOLDER).text_color(f.accent))
                            .child(div().flex_1().min_w_0().truncate().text_color(f.text2).child(self.folder.to_string_lossy().to_string())),
                    )
                    .child(Button::new("zip-change").label("Change…").min_w(px(96.)).on_click(cx.listener(|this, _, window, cx| this.change_folder(window, cx)))),
            )
    }
}
