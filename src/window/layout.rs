//! Layout "Compact" (Preferences › General › Window layout).
//!
//! `window.ui` describes the classic window. Here its parts are taken out and put
//! together differently before the window is shown, so every button, card and list is
//! the same object with the same behaviour in both layouts; only the containers differ.
//!
//! ```text
//! header:  Open (Video, Subtitle) | Undo Redo | Find    title    Save, Logs Rename | menu
//! center:  the lines, or the search for subtitles     | video + controls + panel (Sync, QC)
//!          (Logs and Rename slide over them from the left)
//! bottom:  map of the film, waveform, one row with the zoom, shift and height
//! footer:  lines, line ending, encoding       codec, decoder, audio analysis
//! ```

use adw::prelude::*;
use glib::subclass::prelude::ObjectSubclassIsExt;
use gtk::{gio, glib};

use super::wide_area::WideArea;
use super::GSubtitlerWindow;

/// What the window needs from this layout later.
#[derive(Debug)]
pub struct Wide {
    pub(super) area: WideArea,
    /// "lines" or "find"
    center: gtk::Stack,
    /// "sync" or "qc"
    panel: adw::ViewStack,
    enlarge_btn: gtk::Button,
    /// "Shift all"; its tooltip tells how far the lines are
    pub(super) shift_label: gtk::Label,
    /// On the QC tab: the number of errors or a check mark
    qc_mark: (gtk::Label, gtk::Image),
}

/// Smallest window for a layout (the content can ask for a little more).
pub(super) fn min_size(layout: crate::settings::WindowLayout) -> (i32, i32) {
    match layout {
        crate::settings::WindowLayout::Classic => (1500, 900),
        crate::settings::WindowLayout::Compact => (1000, 860),
    }
}

fn get<T: IsA<glib::Object>>(builder: &gtk::Builder, id: &str) -> T {
    builder.object(id).unwrap_or_else(|| panic!("no #{id} in window.ui"))
}

/// Takes a widget out of its place in the classic window.
fn take<W: IsA<gtk::Widget>>(widget: W) -> W {
    let w = widget.upcast_ref::<gtk::Widget>();
    let Some(parent) = w.parent() else { return widget };
    if let Some(p) = parent.downcast_ref::<gtk::Box>() {
        p.remove(w);
    } else if let Some(p) = parent.downcast_ref::<gtk::ListBox>() {
        p.remove(w);
    } else if let Some(p) = parent.downcast_ref::<gtk::ListBoxRow>() {
        p.set_child(None::<&gtk::Widget>);
    } else if let Some(p) = parent.downcast_ref::<gtk::CenterBox>() {
        p.set_center_widget(None::<&gtk::Widget>);
    } else {
        panic!("cannot take {} out of {}", w.type_(), parent.type_());
    }
    widget
}

fn row(spacing: i32) -> gtk::Box {
    gtk::Box::builder().spacing(spacing).valign(gtk::Align::Center).build()
}

fn separator() -> gtk::Separator {
    gtk::Separator::builder().orientation(gtk::Orientation::Vertical).margin_start(8).margin_end(8).build()
}

/// Short line between two groups of buttons in the header.
pub(super) fn short_separator() -> gtk::Separator {
    let line = separator();
    line.set_valign(gtk::Align::Center);
    line.set_height_request(20);
    line
}

fn scrolled(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(child).build()
}

fn margins(w: &impl IsA<gtk::Widget>, top: i32, side: i32, bottom: i32) {
    w.set_margin_top(top);
    w.set_margin_start(side);
    w.set_margin_end(side);
    w.set_margin_bottom(bottom);
}

impl GSubtitlerWindow {
    /// Fixed for the life of the window: the setting is read once, at the start.
    pub(super) fn wide(&self) -> Option<&Wide> {
        self.imp().wide.get()
    }

    /// Content of the window, made of the parts of `window.ui`.
    pub(super) fn build_wide_layout(&self, b: &gtk::Builder) -> gtk::Widget {
        let toasts = get::<adw::ToastOverlay>(b, "toast_overlay");
        let header = self.wide_header(b);
        let center = wide_center(b);
        let (panel, panel_box, qc_mark) = wide_panel(b);
        let (controls, enlarge_btn) = wide_controls(b);
        let video = take(get::<gtk::Overlay>(b, "video_overlay"));
        let area = WideArea::new(&center, &video, &controls, &panel_box);
        let (bottom, shift_label) = wide_bottom(b);

        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&area);
        content.append(&bottom);

        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_top_bar_style(adw::ToolbarStyle::RaisedBorder);
        toolbar.set_content(Some(&content));
        toolbar.add_bottom_bar(&wide_footer(b));

        if let Some(page) = toasts.parent().and_downcast::<adw::NavigationPage>() {
            page.set_child(None::<&gtk::Widget>);
        }
        toasts.set_child(Some(&toolbar));

        let weak = self.downgrade();
        enlarge_btn.connect_clicked(move |_| {
            if let Some(win) = weak.upgrade() {
                win.toggle_large_video();
            }
        });
        let double = gtk::GestureClick::new();
        let weak = self.downgrade();
        double.connect_pressed(move |_, presses, _, _| {
            if let Some(win) = weak.upgrade().filter(|_| presses == 2) {
                win.toggle_large_video();
            }
        });
        let gl_area = get::<gtk::GLArea>(b, "gl_area");
        gl_area.add_controller(double);
        let weak = self.downgrade();
        gl_area.connect_resize(move |_, _, _| {
            if let Some(win) = weak.upgrade() {
                win.apply_sub_scale();
            }
        });

        self.connect_qc_tab(b, &panel);
        // The same when the window gets smaller
        area.connect_panel_hidden(glib::clone!(#[weak] panel, move || panel.set_visible_child_name("sync")));
        self.connect_find_action(b, &center);

        let _ = self.imp().wide.set(Wide { area, center, panel, enlarge_btn, shift_label, qc_mark });
        toasts.upcast()
    }

    fn wide_header(&self, b: &gtk::Builder) -> adw::HeaderBar {
        let [side, video, subs] =
            ["sidebar_header", "content_header", "subtitle_header"].map(|id| get::<adw::HeaderBar>(b, id));
        let header = adw::HeaderBar::builder().css_classes(["wide-header"]).build();

        // One menu for both kinds of files (open_menu.rs)
        let open = get::<gtk::MenuButton>(b, "video_recent_btn");
        video.remove(&open);
        subs.remove(&get::<gtk::MenuButton>(b, "subtitle_recent_btn"));
        open.set_tooltip_text(Some("Open a video (Ctrl+O) or a subtitle (Ctrl+Shift+O)"));
        header.pack_start(&open);
        header.pack_start(&short_separator());
        for id in ["undo_button", "redo_button"] {
            let btn = get::<gtk::Button>(b, id);
            subs.remove(&btn);
            header.pack_start(&btn);
        }
        header.pack_start(&short_separator());
        let find = gtk::ToggleButton::builder()
            .label("Find Subtitles")
            .tooltip_text("Search Titlovi.com and OpenSubtitles (Ctrl+F)")
            .action_name("win.find-subtitles")
            .build();
        header.pack_start(&find);

        // Name of the video, below it the name of the subtitle
        let title = get::<adw::WindowTitle>(b, "content_title");
        video.set_title_widget(None::<&gtk::Widget>);
        header.set_title_widget(Some(&title));
        let name = get::<gtk::Label>(b, "subtitle_file_name_label");
        let bar = get::<gtk::Box>(b, "subtitle_file_bar");
        let update = glib::clone!(
            #[weak] title, #[strong] name, #[strong] bar,
            move || {
                let text = if bar.get_visible() { name.text() } else { "".into() };
                if title.subtitle() != text {
                    title.set_subtitle(&text);
                }
            }
        );
        update();
        name.connect_label_notify(glib::clone!(#[strong] update, move |_| update()));
        bar.connect_visible_notify(glib::clone!(#[strong] update, move |_| update()));
        title.connect_subtitle_notify(move |_| update());

        let menu = get::<gtk::MenuButton>(b, "menu_button");
        side.remove(&menu);
        header.pack_end(&menu);
        header.pack_end(&short_separator());
        for id in ["rename_button", "log_button"] {
            let btn = get::<gtk::Button>(b, id);
            side.remove(&btn);
            header.pack_end(&btn);
        }
        let save = take(get::<gtk::Button>(b, "save_subtitle_btn"));
        save.set_label("Save");
        margins(&save, 0, 0, 0);
        save.set_hexpand(false);
        save.set_valign(gtk::Align::Center);
        save.set_width_request(84);
        header.pack_end(&save);
        header
    }

    /// The QC tab and "only lines with errors" in the list are one thing. The filter
    /// panel of the classic layout stays outside the window and carries the state, so
    /// the filter works as it does there.
    fn connect_qc_tab(&self, b: &gtk::Builder, panel: &adw::ViewStack) {
        let filter = get::<gtk::Revealer>(b, "qc_filter_revealer");
        let list = panel
            .child_by_name("qc")
            .and_then(|page| page.downcast::<gtk::ScrolledWindow>().ok())
            .and_then(|s| s.child())
            .and_then(|c| c.downcast::<gtk::Viewport>().ok())
            .and_then(|v| v.child())
            .and_then(|b| b.first_child())
            .and_downcast::<gtk::ListBox>()
            .expect("list of the checks");

        panel.connect_visible_child_name_notify(glib::clone!(
            #[strong] filter, #[weak] list,
            move |p| {
                let qc = p.visible_child_name().is_some_and(|n| n == "qc");
                filter.set_reveal_child(qc);
                list.select_row(list.row_at_index(0).as_ref());
            }
        ));
        filter.connect_reveal_child_notify(glib::clone!(
            #[weak] panel,
            move |f| panel.set_visible_child_name(if f.reveals_child() { "qc" } else { "sync" })
        ));

        let weak = self.downgrade();
        list.connect_row_selected(move |_, row| {
            let (Some(win), Some(row)) = (weak.upgrade(), row) else { return };
            let mode = CHECKS.get(row.index() as usize - (row.index() > 0) as usize);
            let mode = if row.index() == 0 { 0 } else { mode.map_or(0, |c| c.mode) };
            if win.imp().qc_filter_mode.replace(mode) != mode {
                win.run_qc_checks();
            }
        });
        // Number of errors, next to each button
        for (i, mode) in std::iter::once(0).chain(CHECKS.map(|c| c.mode)).enumerate() {
            if let Some(count) = list.row_at_index(i as i32).and_then(|r| find_label(r.upcast_ref(), "qc-count")) {
                self.imp().qc_filter_count_labels.borrow_mut().push((mode, count));
            }
        }
    }

    /// Result of the checks, on the tab. `None`: no subtitle.
    pub(super) fn show_qc_mark(&self, errors: Option<usize>) {
        let Some(Wide { qc_mark: (number, ok), .. }) = self.wide() else { return };
        number.set_label(&errors.unwrap_or(0).to_string());
        number.set_visible(errors.is_some_and(|n| n > 0));
        ok.set_visible(errors == Some(0));
    }

    fn connect_find_action(&self, b: &gtk::Builder, center: &gtk::Stack) {
        let action = gio::SimpleAction::new_stateful("find-subtitles", None, &false.to_variant());
        action.connect_activate(glib::clone!(
            #[weak] center,
            move |action, _| {
                let on = !action.state().and_then(|s| s.get::<bool>()).unwrap_or(false);
                action.set_state(&on.to_variant());
                center.set_visible_child_name(if on { "find" } else { "lines" });
            }
        ));
        self.add_action(&action);

        // No subtitle yet: the search is the other way to get one
        let online = gtk::Button::builder()
            .label("Find Online")
            .halign(gtk::Align::Center)
            .width_request(166)
            .height_request(38)
            .action_name("win.find-subtitles")
            .build();
        let choose = get::<gtk::Button>(b, "choose_subtitle_button");
        get::<gtk::Box>(b, "subtitle_empty_state").insert_child_after(&online, Some(&choose));
    }

    /// A subtitle was opened or downloaded: its lines, not the search.
    pub(super) fn show_lines(&self) {
        let Some(wide) = self.wide() else { return };
        if let Some(action) = self.lookup_action("find-subtitles").and_downcast::<gio::SimpleAction>() {
            action.set_state(&false.to_variant());
        }
        wide.center.set_visible_child_name("lines");
    }

    /// This layout has "Enlarge Video" and "Find Subtitles" (Keyboard Shortcuts).
    pub(crate) fn has_large_video(&self) -> bool {
        self.wide().is_some()
    }

    pub(crate) fn has_enlarged_video(&self) -> bool {
        self.wide().is_some_and(|w| w.area.is_enlarged())
    }

    /// The text over a small video would be too small to read.
    pub(super) fn apply_sub_scale(&self) {
        if self.wide().is_none() {
            return;
        }
        let scale = f64::from(crate::settings::SETTINGS.lock().unwrap().sub_scale) / 100.0;
        let height = self.imp().gl_area.borrow().as_ref().map_or(0, |a| a.height());
        let scale = scale * text_scale(height);
        if let Ok(p) = self.imp().player.try_borrow() {
            p.set_property_string("sub-scale", &format!("{scale:.2}"));
        }
    }

    /// Contents of the rows of the list: one of them, or all.
    fn each_line_box(&self, only: Option<usize>, f: impl Fn(usize, &gtk::Widget)) {
        let Some(list) = self.imp().subtitle_list_box.borrow().clone() else { return };
        let mut i = only.unwrap_or(0);
        while let Some(row) = list.row_at_index(i as i32) {
            if let Some(line) = row.child() {
                f(i, &line);
            }
            i += 1;
            if only.is_some() {
                break;
            }
        }
    }

    /// Right end of the rows: how far each line is from the saved file. Empty when the
    /// lines are not the same ones any more (split, merged or deleted).
    pub(super) fn update_line_shifts(&self, only: Option<usize>) {
        if self.wide().is_none() {
            return;
        }
        let history = self.imp().history.borrow();
        let (saved, now) = (history.saved(), self.imp().subtitle_entries.borrow());
        self.each_line_box(only, |i, line| {
            let mut part = line.last_child();
            while let Some(p) = part {
                if p.has_css_class("line-shift") {
                    let by = match (saved.get(i), now.get(i)) {
                        (Some(a), Some(b)) if saved.len() == now.len() => b.start_ms as i64 - a.start_ms as i64,
                        _ => 0,
                    };
                    let text = if by.abs() < 50 { String::new() } else { super::auto_sync::seconds(by) };
                    p.downcast_ref::<gtk::Label>().unwrap().set_label(&text);
                    break;
                }
                part = p.prev_sibling();
            }
        });
    }

    fn toggle_large_video(&self) {
        if let Some(wide) = self.wide() {
            self.set_large_video(!wide.area.is_enlarged());
        }
    }

    /// Esc: closes what is on top (Rename, Logs), then makes an enlarged video small
    /// again. False: nothing to do.
    pub(super) fn step_back(&self) -> bool {
        // A dialog that cannot be closed now
        if self.visible_dialog().is_some() {
            return false;
        }
        let imp = self.imp();
        for panel in [&imp.rename_split_view, &imp.log_split_view] {
            let panel = panel.borrow().clone();
            if let Some(panel) = panel.filter(|p| p.shows_sidebar()) {
                panel.set_show_sidebar(false);
                return true;
            }
        }
        let large = !self.is_at_start() && self.has_enlarged_video();
        if large {
            self.set_large_video(false);
        }
        large
    }

    /// The user opens another file while the video is enlarged: its sync comes first.
    pub(super) fn leave_large_video(&self) {
        if let Some(wide) = self.wide().filter(|w| w.area.is_enlarged()) {
            self.set_large_video(false);
            wide.panel.set_visible_child_name("sync");
        }
    }

    pub(crate) fn set_large_video(&self, on: bool) {
        let Some(wide) = self.wide().filter(|w| w.area.is_enlarged() != on) else { return };
        wide.area.set_enlarged(on);
        // The filter of a hidden QC tab must not stay on
        if !wide.area.shows_panel() {
            wide.panel.set_visible_child_name("sync");
        }
        self.each_line_box(None, |_, line| {
            let mut part = line.first_child();
            while let Some(p) = part {
                if p.has_css_class(SMALL_VIDEO_ONLY) {
                    p.set_visible(!on);
                }
                part = p.next_sibling();
            }
        });
        // The rows have other heights now
        self.scroll_to_selected();
        let (icon, tip) = if on {
            ("view-restore-symbolic", "Small Video (Esc, F9 or double-click on it)")
        } else {
            ("view-fullscreen-symbolic", ENLARGE_TIP)
        };
        wide.enlarge_btn.set_icon_name(icon);
        wide.enlarge_btn.set_tooltip_text(Some(tip));
    }
}

const ENLARGE_TIP: &str = "Enlarge Video (F9 or double-click on it)";

/// Labels of a row that make room for the text while the video is large.
pub(super) const SMALL_VIDEO_ONLY: &str = "small-video-only";

/// Size of the subtitle over a video of this height, times the one from Preferences.
fn text_scale(video_height: i32) -> f64 {
    const SMALL: (f64, f64) = (235.0, 1.7);
    const LARGE: f64 = 500.0;
    let part = ((LARGE - f64::from(video_height)) / (LARGE - SMALL.0)).clamp(0.0, 1.0);
    1.0 + part * (SMALL.1 - 1.0)
}

/// A row of the QC card, made of the parts of a row of `window.ui`.
struct Check {
    title: &'static str,
    row: &'static str,
    icon: &'static str,
    fix: &'static str,
    /// Its filter (`qc_filter_mode`).
    mode: u8,
}

const fn check(title: &'static str, row: &'static str, icon: &'static str, fix: &'static str, mode: u8) -> Check {
    Check { title, row, icon, fix, mode }
}

const CHECKS: [Check; 6] = [
    check("Overlaps and gaps", "overlap_status_row", "overlap_status_icon", "fix_overlap_button", 1),
    check("Characters per line", "char_count_status_row", "char_count_status_icon", "fix_char_count_button", 3),
    check("Lines per subtitle", "line_count_status_row", "line_count_status_icon", "fix_line_count_button", 2),
    check("Minimum duration", "min_duration_status_row", "min_duration_status_icon", "fix_min_duration_button", 4),
    check("Maximum duration", "max_duration_status_row", "max_duration_status_icon", "fix_max_duration_button", 5),
    check("Valid timestamps", "invalid_ts_status_row", "invalid_ts_status_icon", "fix_invalid_ts_button", 6),
];

fn find_label(w: &gtk::Widget, name: &str) -> Option<gtk::Label> {
    if w.widget_name() == name {
        return w.clone().downcast().ok();
    }
    let mut child = w.first_child();
    while let Some(c) = child {
        if let Some(found) = find_label(&c, name) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}

/// The lines and the search for subtitles, one at a time.
fn wide_center(b: &gtk::Builder) -> gtk::Stack {
    let lines = get::<gtk::Frame>(b, "subtitle_frame");
    get::<adw::ToolbarView>(b, "subtitle_toolbar").set_content(None::<&gtk::Widget>);
    margins(&lines, 12, 12, 12);
    // Left of the column with the shifts
    get::<gtk::Revealer>(b, "subtitle_jump_revealer").set_margin_end(88);

    let find = get::<gtk::Box>(b, "subtitles_tab_content");
    get::<adw::ViewStack>(b, "sidebar_view_stack").remove(&find);
    margins(&find, 12, 12, 12);

    // One row instead of a narrow column: site, title, Search
    let source = take(get::<adw::ToggleGroup>(b, "sub_source_group"));
    let title = take(get::<gtk::Box>(b, "osub_search_box"));
    let search = take(get::<gtk::Button>(b, "osub_search_btn"));
    if let Some(heading) = find.first_child() {
        find.remove(&heading);
    }
    source.set_hexpand(false);
    source.set_valign(gtk::Align::Center);
    title.set_hexpand(true);
    title.add_css_class("one-line");
    search.set_hexpand(false);
    search.set_margin_top(0);
    search.set_valign(gtk::Align::Center);
    search.set_width_request(190);
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    top.append(&source);
    top.append(&title);
    top.append(&search);
    find.prepend(&top);

    let status = take(get::<gtk::Label>(b, "osub_status_label"));
    status.set_hexpand(true);
    let languages = take(get::<gtk::Label>(b, "sidebar_languages_label"));
    let info = row(12);
    info.append(&status);
    info.append(&languages);
    find.insert_child_after(&info, Some(&top));

    let download = take(get::<gtk::Button>(b, "osub_download_btn"));
    download.set_visible(true);
    download.set_hexpand(false);
    download.set_halign(gtk::Align::End);
    download.set_width_request(190);
    margins(&download, 4, 0, 0);
    find.append(&download);

    // Each page with its own width: next to a large video the list is narrower than the search
    let center =
        gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).hhomogeneous(false).build();
    center.add_named(&lines, Some("lines"));
    center.add_named(&find, Some("find"));
    center
}

/// Sync and QC under the video.
fn wide_panel(b: &gtk::Builder) -> (adw::ViewStack, gtk::Box, (gtk::Label, gtk::Image)) {
    let page = |children: &[&gtk::Widget]| {
        let content = gtk::Box::new(gtk::Orientation::Vertical, 10);
        margins(&content, 6, 12, 10);
        for child in children {
            content.append(*child);
        }
        scrolled(&content)
    };
    let stack = adw::ViewStack::builder().vexpand(true).build();

    let results = get::<adw::ActionRow>(b, "auto_sync_status_row").parent().and_downcast::<gtk::ListBox>().unwrap();
    let results = take(results);
    let apply = take(get::<gtk::Button>(b, "sync_to_audio_btn"));
    // Below the scrolled part: in a low window the button must not scroll away
    let sync = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let scrolled = page(&[results.upcast_ref()]);
    scrolled.set_propagate_natural_height(true);
    scrolled.set_vexpand(false);
    sync.append(&scrolled);
    margins(&apply, 0, 12, 10);
    sync.append(&apply);
    stack.add_titled_with_icon(&sync, Some("sync"), "Sync", "gsubtitler-sync-symbolic");

    // One card: a click on a row shows only its lines
    let checks = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .css_classes(["boxed-list", "qc-checks"])
        .build();
    // Every row: icon, name, number of errors, button; all buttons have one size
    let add_row = |title: &str, icon: &gtk::Image, fix: &gtk::Button| {
        let row = adw::ActionRow::builder().title(title).build();
        let count = gtk::Label::builder().name("qc-count").css_classes(["error", "numeric"]).visible(false).build();
        fix.set_width_request(76);
        count.set_margin_end(6);
        row.add_prefix(icon);
        row.add_suffix(&count);
        row.add_suffix(fix);
        checks.append(&row);
        row
    };
    let fix_all = gtk::Button::builder()
        .label("Fix All")
        .action_name("win.fix-all")
        .tooltip_text("Runs every fix below, one after another (undo with Ctrl+Z)")
        .valign(gtk::Align::Center)
        .css_classes(["suggested-action", "soft"])
        .build();
    let all = add_row("All errors", &gtk::Image::from_icon_name("gsubtitler-qc-symbolic"), &fix_all);
    all.set_tooltip_text(Some("Lines with any error"));
    for check in CHECKS {
        let old = get::<adw::ActionRow>(b, check.row);
        let (icon, fix) = (get::<gtk::Image>(b, check.icon), get::<gtk::Button>(b, check.fix));
        old.remove(&icon);
        old.remove(&fix);
        fix.remove_css_class("analyze-audio-btn");
        let new = add_row(check.title, &icon, &fix);
        // "All subs ≤ 6s": the limit from Preferences
        old.bind_property("title", &new, "tooltip-text").sync_create().build();
    }
    let qc = page(&[checks.upcast_ref()]);
    stack.add_titled_with_icon(&qc, Some("qc"), "QC", "gsubtitler-qc-symbolic");
    same_height(&checks, &qc, &results, &scrolled, &apply);

    // The switcher of the classic sidebar; a number in place of its red dot
    let switcher = take(get::<gtk::Overlay>(b, "sidebar_switcher_overlay"));
    get::<adw::InlineViewSwitcher>(b, "sidebar_view_switcher").set_stack(Some(&stack));
    let number = gtk::Label::builder().css_classes(["qc-mark", "error", "numeric"]).build();
    let ok = gtk::Image::builder().icon_name("gsubtitler-check-symbolic").css_classes(["qc-mark", "success"]).build();
    for mark in [number.upcast_ref::<gtk::Widget>(), ok.upcast_ref()] {
        mark.set_halign(gtk::Align::End);
        mark.set_valign(gtk::Align::Center);
        mark.set_margin_end(16);
        mark.set_visible(false);
        // The click goes to the tab
        mark.set_can_target(false);
        switcher.add_overlay(mark);
    }
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 0);
    margins(&switcher, 2, 12, 4);
    panel.append(&switcher);
    panel.append(&stack);
    (stack, panel, (number, ok))
}

/// The card of the checks ends where the button of the Sync tab does: its rows share that
/// height, also when a low window leaves less of it.
fn same_height(
    checks: &gtk::ListBox,
    qc_page: &gtk::ScrolledWindow,
    results: &gtk::ListBox,
    sync_page: &gtk::ScrolledWindow,
    apply: &gtk::Button,
) {
    // Margins of the content of a page, see `wide_panel`
    const TOP: i32 = 6;
    const BOTTOM: i32 = 10;
    let natural = |w: &gtk::Widget| w.measure(gtk::Orientation::Vertical, -1).1;
    let set = glib::clone!(
        #[weak] checks, #[weak] results, #[weak] apply,
        move |height: i32| {
            // `apply` is measured without its own margin below
            let button = natural(apply.upcast_ref()) - BOTTOM;
            let all = (natural(results.upcast_ref()) + BOTTOM + button).min(height);
            let rows = CHECKS.len() as i32 + 1;
            for i in 0..rows {
                if let Some(row) = checks.row_at_index(i) {
                    row.set_height_request(all / rows + i32::from(i < all % rows));
                }
            }
        }
    );
    // After the layout that changed it
    let later = move |height: i32| {
        let set = set.clone();
        glib::idle_add_local_full(glib::Priority::HIGH_IDLE, move || {
            set(height);
            glib::ControlFlow::Break
        });
    };
    // Only the page in front gets a size, so both are followed
    qc_page.vadjustment().connect_page_size_notify(glib::clone!(
        #[strong] later,
        move |a| if a.page_size() > 0.0 { later(a.page_size() as i32 - TOP - BOTTOM) }
    ));
    sync_page.vadjustment().connect_page_size_notify(glib::clone!(
        #[weak] apply,
        move |a| if a.page_size() > 0.0 { later(a.page_size() as i32 - TOP + natural(apply.upcast_ref()) - BOTTOM) }
    ));
}

/// Position with the times, below it the buttons.
fn wide_controls(b: &gtk::Builder) -> (gtk::Box, gtk::Button) {
    let position = row(4);
    margins(&position, 0, 16, 0);
    let scale = take(get::<gtk::Scale>(b, "position_scale"));
    margins(&scale, 0, 0, 0);
    position.append(&take(get::<gtk::Label>(b, "current_time_label")));
    position.append(&scale);
    position.append(&take(get::<gtk::Label>(b, "duration_label")));

    let tracks = row(2);
    tracks.append(&take(get::<gtk::MenuButton>(b, "audio_track_button")));
    tracks.append(&take(get::<gtk::MenuButton>(b, "subtitle_track_button")));
    let view = row(2);
    let video_header = get::<adw::HeaderBar>(b, "content_header");
    let stats = get::<gtk::Button>(b, "info_button");
    // F9 is wired to this button (imp.rs)
    let enlarge = get::<gtk::Button>(b, "toggle_sidebar_button");
    enlarge.set_icon_name("view-fullscreen-symbolic");
    enlarge.set_tooltip_text(Some(ENLARGE_TIP));
    for btn in [&stats, &enlarge] {
        video_header.remove(btn);
        btn.add_css_class("flat");
        view.append(btn);
    }
    let buttons = gtk::CenterBox::new();
    margins(&buttons, 0, 10, 6);
    buttons.set_start_widget(Some(&tracks));
    buttons.set_center_widget(Some(&take(get::<gtk::Box>(b, "transport_box"))));
    buttons.set_end_widget(Some(&view));

    let controls = gtk::Box::new(gtk::Orientation::Vertical, 0);
    controls.append(&position);
    controls.append(&buttons);
    (controls, enlarge)
}

/// Map of the film, waveform and one row of tools: zoom | shift | next mismatch | height.
fn wide_bottom(b: &gtk::Builder) -> (gtk::Box, gtk::Label) {
    let bottom = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["wide-bottom"]).build();
    let map = get::<gtk::DrawingArea>(b, "film_map").parent().and_downcast::<gtk::Frame>().unwrap();
    margins(&map, 10, 12, 8);
    bottom.append(&take(map));
    bottom.append(&take(get::<gtk::Frame>(b, "waveform_area")));

    let tools = get::<gtk::Scale>(b, "waveform_zoom_scale").parent().and_downcast::<gtk::Box>().unwrap();
    let tools = take(tools);
    let next = take(get::<gtk::Button>(b, "next_mismatch_btn"));
    next.set_hexpand(false);

    // "Shift all lines" of the sidebar
    let shift = take(get::<gtk::Button>(b, "shift_back_1s").parent().and_downcast::<gtk::Box>().unwrap());
    margins(&shift, 0, 0, 0);
    shift.set_spacing(0);
    shift.set_homogeneous(false);
    shift.set_valign(gtk::Align::Center);
    shift.add_css_class("linked");
    let shift_label = gtk::Label::new(Some("Shift all"));

    let middle = row(8);
    middle.set_hexpand(true);
    middle.set_margin_start(12);
    middle.append(&shift_label);
    middle.append(&shift);
    let zoom_label = get::<gtk::Label>(b, "waveform_zoom_label");
    tools.insert_child_after(&middle, Some(&zoom_label));
    tools.insert_child_after(&next, Some(&middle));
    tools.insert_child_after(&separator(), Some(&next));
    get::<gtk::Scale>(b, "waveform_zoom_scale").set_width_request(88);
    margins(&tools, 4, 12, 8);
    bottom.append(&tools);
    (bottom, shift_label)
}

fn wide_footer(b: &gtk::Builder) -> gtk::Box {
    let footer = gtk::Box::builder().spacing(12).css_classes(["toolbar", "wide-footer"]).build();
    margins(&footer, 0, 6, 0);
    let count = take(get::<gtk::Label>(b, "subtitle_count_label"));
    count.set_hexpand(false);
    count.set_width_chars(13);
    footer.append(&count);
    footer.append(&take(get::<gtk::Label>(b, "subtitle_line_ending_label")));
    let encoding = take(get::<gtk::MenuButton>(b, "encoding_button"));
    encoding.set_css_classes(&["raised"]);
    // Always there; without a subtitle it cannot be pressed (encoding_menu.rs)
    encoding.set_visible(true);
    encoding.set_sensitive(false);
    encoding.set_label("Encoding");
    footer.append(&encoding);

    // Right half (messages come in the middle): the video, then Files › Audio analysis
    // of the classic sidebar. Fixed widths, so the progress moves nothing.
    let codec = take(get::<gtk::Label>(b, "video_codec_label"));
    codec.set_hexpand(true);
    codec.set_halign(gtk::Align::End);
    footer.append(&codec);
    footer.append(&separator());
    let analysis = get::<adw::ActionRow>(b, "analysis_row");
    let sound = gtk::Label::builder()
        .css_classes(["dim-label"])
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .width_chars(29)
        .max_width_chars(29)
        .xalign(1.0)
        .build();
    analysis.bind_property("subtitle", &sound, "label").sync_create().build();
    analysis.bind_property("tooltip-text", &sound, "tooltip-text").sync_create().build();
    let analyze = get::<gtk::Button>(b, "analyze_btn");
    analysis.remove(&analyze);
    analyze.set_width_request(84);
    analyze.set_valign(gtk::Align::Center);
    footer.append(&sound);
    footer.append(&analyze);
    footer
}
