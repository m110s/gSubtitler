//! "Open": recent files and the file picker. The classic layout has one menu for videos
//! and one for subtitles; the other layout has a single menu with two tabs.

use adw::prelude::*;
use glib::subclass::prelude::ObjectSubclassIsExt;
use gtk::glib;
use std::path::Path;
use std::rc::Rc;

use super::GSubtitlerWindow;

/// Menu of the classic layout.
pub(super) fn recent_popover(is_video: bool, window: &GSubtitlerWindow) -> gtk::Popover {
    let popover = gtk::Popover::new();
    let files = recent_files(is_video, false, &popover, window);
    files.set_width_request(360);
    files.set_margin_top(4);
    files.set_margin_bottom(8);
    popover.set_child(Some(&files));
    popover
}

/// Video | Subtitle, each with the name of the file that is open; below it the files.
pub(super) fn open_popover(window: &GSubtitlerWindow) -> gtk::Popover {
    let popover = gtk::Popover::builder().halign(gtk::Align::Start).css_classes(["open-menu"]).build();
    let kinds = adw::ToggleGroup::builder().homogeneous(true).hexpand(true).css_classes(["open-kinds"]).build();
    let pages = gtk::Stack::new();
    let mut names = Vec::new();
    for (id, title, icon) in
        [("video", "Video", "video-x-generic-symbolic"), ("subtitle", "Subtitle", "gsubtitler-subtitles-symbolic")]
    {
        let heading = gtk::Box::builder().spacing(8).halign(gtk::Align::Center).build();
        heading.append(&gtk::Image::from_icon_name(icon));
        heading.append(&gtk::Label::builder().label(title).css_classes(["heading"]).build());
        let name = gtk::Label::builder()
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .width_chars(26)
            .max_width_chars(26)
            .css_classes(["dim-label", "caption"])
            .build();
        let face = gtk::Box::new(gtk::Orientation::Vertical, 2);
        face.append(&heading);
        face.append(&name);
        kinds.add(adw::Toggle::builder().name(id).child(&face).build());
        pages.add_named(&recent_files(id == "video", true, &popover, window), Some(id));
        names.push(name);
    }
    kinds.bind_property("active-name", &pages, "visible-child-name").sync_create().build();

    let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
    content.set_width_request(460);
    content.append(&kinds);
    content.append(&pages);
    popover.set_child(Some(&content));

    let weak = window.downgrade();
    popover.connect_show(move |_| {
        let Some(win) = weak.upgrade() else { return };
        let imp = win.imp();
        let video = imp.current_video_path_thumb.borrow().clone().filter(|_| imp.has_video.get());
        let subtitle = imp.subtitle_path.borrow().as_ref().map(|p| p.to_string_lossy().into_owned());
        // The one that is missing; otherwise the last one used
        match (&video, &subtitle) {
            (None, _) => kinds.set_active_name(Some("video")),
            (_, None) => kinds.set_active_name(Some("subtitle")),
            _ => {}
        }
        for (label, path, none) in [(&names[0], &video, "No video open"), (&names[1], &subtitle, "No subtitle open")] {
            let name = path.as_ref().and_then(|p| Path::new(p).file_name()).map(|n| n.to_string_lossy().into_owned());
            label.set_label(name.as_deref().unwrap_or(none));
        }
    });
    popover
}

/// Recent files of one kind, with the search, "Browse" and "Clear". Read again every
/// time `popover` opens. `tab`: a page of the menu with two tabs.
fn recent_files(is_video: bool, tab: bool, popover: &gtk::Popover, window: &GSubtitlerWindow) -> gtk::Box {
    let window_weak = window.downgrade();
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);

    let search_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    search_row.set_margin_start(8);
    search_row.set_margin_end(8);
    search_row.set_margin_top(8);
    search_row.set_margin_bottom(10);

    let search = gtk::SearchEntry::new();
    search.set_hexpand(true);
    search.set_placeholder_text(Some(if is_video { "Search videos…" } else { "Search subtitles…" }));

    let open_btn = gtk::Button::new();
    open_btn.set_icon_name("gsubtitler-open-file-symbolic");
    open_btn.add_css_class("flat");
    open_btn.set_valign(gtk::Align::Center);
    open_btn.set_tooltip_text(Some(if is_video { "Open video file…" } else { "Open subtitle file…" }));

    search_row.append(&search);
    search_row.append(&open_btn);

    let scroll = gtk::ScrolledWindow::new();
    scroll.set_height_request(240);
    scroll.set_margin_start(8);
    scroll.set_margin_end(8);
    scroll.set_vexpand(true);

    let listbox = gtk::ListBox::new();
    listbox.add_css_class("boxed-list");
    listbox.set_selection_mode(gtk::SelectionMode::None);
    scroll.set_child(Some(&listbox));

    let clear_btn = gtk::Button::with_label(if is_video { "Clear Recent Videos" } else { "Clear Recent Subtitles" });
    clear_btn.add_css_class("flat");
    clear_btn.add_css_class("dim-label");
    clear_btn.set_margin_top(4);
    clear_btn.set_margin_start(8);
    clear_btn.set_margin_end(8);
    clear_btn.set_margin_bottom(4);

    if tab {
        for w in [search_row.upcast_ref::<gtk::Widget>(), scroll.upcast_ref(), clear_btn.upcast_ref()] {
            w.set_margin_start(0);
            w.set_margin_end(0);
        }
        open_btn.set_label("Browse…");
        open_btn.remove_css_class("flat");
        search_row.set_spacing(8);
        // Five rows and a half: more of them below
        scroll.set_height_request(302);
        scroll.add_css_class("card");
        scroll.set_overflow(gtk::Overflow::Hidden);
        listbox.remove_css_class("boxed-list");
        listbox.add_css_class("open-files");
        clear_btn.set_margin_bottom(0);
    }

    outer.append(&search_row);
    outer.append(&scroll);
    outer.append(&clear_btn);

    // Open file button — close popover and open file picker
    {
        let window_weak = window_weak.clone();
        let popover_weak = popover.downgrade();
        open_btn.connect_clicked(move |_| {
            if let Some(p) = popover_weak.upgrade() {
                p.popdown();
            }
            if let Some(window) = window_weak.upgrade() {
                if is_video {
                    window.open_video_file();
                } else {
                    window.open_subtitle_file();
                }
            }
        });
    }

    // Populate function using Rc<dyn Fn()>
    let populate = {
        let listbox = listbox.clone();
        let search = search.clone();
        Rc::new(move || {
            while let Some(child) = listbox.first_child() {
                listbox.remove(&child);
            }
            let query = search.text().to_lowercase();
            let files = crate::recent_files::load();
            let filtered: Vec<_> = files.into_iter().filter(|f| {
                let right_type = if is_video { crate::recent_files::is_video(&f.path) } else { crate::recent_files::is_subtitle(&f.path) };
                let matches = query.is_empty() || f.filename.to_lowercase().contains(&query) || f.folder.to_lowercase().contains(&query);
                right_type && matches
            }).collect();

            for file in filtered {
                let exists = std::path::Path::new(&file.path).exists();
                let row = gtk::ListBoxRow::new();
                row.set_activatable(exists);

                let hbox = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                hbox.set_margin_start(8);
                hbox.set_margin_end(4);
                hbox.set_margin_top(8);
                hbox.set_margin_bottom(8);

                let icon = gtk::Image::from_icon_name(
                    if !exists { "dialog-warning-symbolic" }
                    else if is_video { "video-x-generic-symbolic" }
                    else { "gsubtitler-subtitles-symbolic" }
                );
                if exists { icon.add_css_class("accent"); } else { icon.add_css_class("dim-label"); }

                let info = gtk::Box::new(gtk::Orientation::Vertical, 2);
                info.set_hexpand(true);
                info.set_halign(gtk::Align::Fill);

                let name_label = gtk::Label::new(Some(&file.filename));
                name_label.set_halign(gtk::Align::Start);
                name_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                name_label.set_tooltip_text(Some(&file.filename));
                if !exists { name_label.add_css_class("dim-label"); }

                let path_label = gtk::Label::new(Some(&file.folder));
                path_label.set_halign(gtk::Align::Start);
                path_label.set_ellipsize(gtk::pango::EllipsizeMode::Start);
                path_label.add_css_class("caption");
                path_label.add_css_class("dim-label");

                info.append(&name_label);
                info.append(&path_label);

                let remove_btn = gtk::Button::new();
                remove_btn.set_icon_name("window-close-symbolic");
                remove_btn.add_css_class("flat");
                remove_btn.add_css_class("circular");
                remove_btn.set_valign(gtk::Align::Center);

                hbox.append(&icon);
                hbox.append(&info);
                hbox.append(&remove_btn);
                row.set_child(Some(&hbox));
                unsafe { row.set_data("file_path", file.path.clone()); }

                // Remove button → remove row directly
                {
                    let file_path = file.path.clone();
                    let row_weak = row.downgrade();
                    remove_btn.connect_clicked(move |_| {
                        crate::recent_files::remove(&file_path);
                        if let Some(r) = row_weak.upgrade() {
                            if let Some(lb) = r.parent().and_then(|p| p.downcast::<gtk::ListBox>().ok()) {
                                lb.remove(&r);
                            }
                        }
                    });
                }

                listbox.append(&row);
            }
        }) as Rc<dyn Fn()>
    };

    // Activate row on mouse click
    {
        let window_weak = window_weak.clone();
        let popover_weak = popover.downgrade();
        listbox.connect_row_activated(move |_, row| {
            let path: Option<String> = unsafe {
                row.data::<String>("file_path").map(|p| p.as_ref().clone())
            };
            if let Some(file_path) = path {
                if let Some(window) = window_weak.upgrade() {
                    if is_video {
                        window.open_video(std::path::PathBuf::from(file_path));
                    } else {
                        window.load_subtitle_file(std::path::PathBuf::from(file_path));
                    }
                    if let Some(p) = popover_weak.upgrade() {
                        p.popdown();
                    }
                }
            }
        });
    }

    // Refresh on popover open
    {
        let populate = populate.clone();
        popover.connect_show(move |_| populate());
    }

    // Search changed
    {
        let populate = populate.clone();
        search.connect_search_changed(move |_| populate());
    }

    // Clear button
    {
        let populate = populate.clone();
        clear_btn.connect_clicked(move |_| {
            if is_video { crate::recent_files::clear_videos(); } else { crate::recent_files::clear_subtitles(); }
            populate();
        });
    }

    outer
}
