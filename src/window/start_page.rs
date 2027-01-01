//! Opening files: the start page (no file is open), files dropped anywhere on the window,
//! and what the window offers in place of the one that is missing.
//!
//! The start page is the same in both layouts: one header with what works without files,
//! the rest is one drop area. The first file, video or subtitle, brings the whole window;
//! the place of the other one then asks for it. Whatever is opened next fills that place,
//! also when the names have nothing in common.

use adw::prelude::*;
use glib::subclass::prelude::ObjectSubclassIsExt;
use gsubtitler_core::pairing;
use gtk::{gdk, gio, glib};
use std::path::{Path, PathBuf};

use super::GSubtitlerWindow;

/// What the window needs from here later.
#[derive(Debug)]
pub struct StartPage {
    /// "start" or "window"
    stack: gtk::Stack,
    toasts: adw::ToastOverlay,
    zone: gtk::Box,
    title: gtk::Label,
    menu: gtk::MenuButton,
    /// In place of the video while there is none
    no_video: gtk::Box,
    /// Files that may be the missing video or subtitle
    nearby_videos: gtk::Box,
    nearby_subtitles: gtk::Box,
}

const TITLE: &str = "Drop a Video and Its Subtitle Here";

/// Also the kinds that are not in our list but the system knows ("Open With": .ogv, .3gp).
fn is_video(path: &Path) -> bool {
    use crate::utils::{is_subtitle_file, is_video_file};
    let known = || gio::content_type_guess(Some(path), None::<&[u8]>).0.starts_with("video/");
    is_video_file(path) || (!is_subtitle_file(path) && known())
}

/// Kinds of files that are dragged over the window.
#[derive(Clone, Copy, Default, PartialEq)]
struct Kinds {
    video: bool,
    subtitle: bool,
}

impl Kinds {
    fn of(files: &[PathBuf]) -> Kinds {
        Kinds {
            video: files.iter().any(|f| is_video(f)),
            subtitle: files.iter().any(|f| crate::utils::is_subtitle_file(f)),
        }
    }
}

fn paths(value: Option<glib::Value>) -> Vec<PathBuf> {
    let list = value.and_then(|v| v.get::<gdk::FileList>().ok());
    list.map(|l| l.files().iter().filter_map(|f| f.path()).collect()).unwrap_or_default()
}

fn set_drop_class(w: &impl IsA<gtk::Widget>, on: bool) {
    if on {
        w.add_css_class("drop-active");
    } else {
        w.remove_css_class("drop-active");
    }
}

fn icon(name: &str, size: i32, class: &str) -> gtk::Image {
    gtk::Image::builder().icon_name(name).pixel_size(size).css_classes([class]).build()
}

/// A short list of files under the buttons of an empty place, filled by `show_nearby`.
fn nearby_box() -> gtk::Box {
    gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_top(6).visible(false).build()
}

impl GSubtitlerWindow {
    pub(super) fn start_page(&self) -> Option<&StartPage> {
        self.imp().start_page.get()
    }

    /// No file is open.
    pub(crate) fn is_at_start(&self) -> bool {
        !self.has_open_video() && self.imp().subtitle_path.borrow().is_none()
    }

    fn has_open_video(&self) -> bool {
        self.imp().current_video_path_thumb.borrow().is_some()
    }

    /// The start page over `content`, the window with its files.
    pub(super) fn build_start_page(&self, b: &gtk::Builder, content: &gtk::Widget) -> gtk::Widget {
        let header = adw::HeaderBar::builder()
            .css_classes(["wide-header"])
            .title_widget(&adw::WindowTitle::new("gSubtitler", ""))
            .build();
        let open = gtk::MenuButton::builder()
            .label("Open")
            .always_show_arrow(true)
            .popover(&super::open_menu::open_popover(self))
            .tooltip_text("Open a video (Ctrl+O) or a subtitle (Ctrl+Shift+O)")
            .build();
        header.pack_start(&open);
        let model = b.object::<gio::MenuModel>("primary_menu").expect("primary_menu");
        let menu = gtk::MenuButton::builder()
            .icon_name("gsubtitler-open-menu-symbolic")
            .menu_model(&model)
            .tooltip_text("Main Menu (F10)")
            .build();
        header.pack_end(&menu);
        header.pack_end(&super::layout::short_separator());
        for id in ["rename_button", "log_button"] {
            let known = b.object::<gtk::Button>(id).expect("button of the header");
            let action = if id == "log_button" { "win.toggle-logs" } else { "win.rename-subtitles" };
            let btn = gtk::Button::builder().action_name(action).build();
            btn.set_icon_name(&known.icon_name().unwrap_or_default());
            btn.set_tooltip_text(known.tooltip_text().as_deref());
            header.pack_end(&btn);
        }

        let icons = gtk::Box::builder().spacing(28).halign(gtk::Align::Center).margin_bottom(12).build();
        icons.append(&icon("video-x-generic-symbolic", 80, "accent"));
        icons.append(&icon("gsubtitler-subtitles-symbolic", 80, "accent"));
        let title = gtk::Label::builder()
            .label(TITLE)
            .wrap(true)
            .justify(gtk::Justification::Center)
            .css_classes(["title-1"])
            .build();
        let about = gtk::Label::builder()
            .label("Together or one by one, in any order. Files with the same name find each other.")
            .wrap(true)
            .justify(gtk::Justification::Center)
            .css_classes(["dim-label"])
            .build();
        let choose = gtk::Button::builder()
            .label("Open Files…")
            .action_name("win.open-files")
            .halign(gtk::Align::Center)
            .width_request(170)
            .margin_top(18)
            .css_classes(["suggested-action", "soft"])
            .build();
        let text = gtk::Box::new(gtk::Orientation::Vertical, 12);
        for part in [icons.upcast_ref::<gtk::Widget>(), title.upcast_ref(), about.upcast_ref(), choose.upcast_ref()] {
            text.append(part);
        }
        let clamp =
            adw::Clamp::builder().maximum_size(640).valign(gtk::Align::Center).vexpand(true).child(&text).build();
        let zone = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(["dnd-area"])
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();
        zone.append(&clamp);

        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&zone));
        let page = adw::ToolbarView::builder().top_bar_style(adw::ToolbarStyle::RaisedBorder).content(&toasts).build();
        page.add_top_bar(&header);

        let stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .build();
        stack.add_named(&page, Some("start"));
        stack.add_named(content, Some("window"));

        let (no_video, nearby_videos) = no_video();
        b.object::<gtk::Overlay>("video_overlay").expect("video_overlay").add_overlay(&no_video);
        let nearby_subtitles = nearby_box();
        b.object::<gtk::Box>("subtitle_empty_state").expect("subtitle_empty_state").append(&nearby_subtitles);

        let action = gio::SimpleAction::new("open-files", None);
        let weak = self.downgrade();
        action.connect_activate(move |_, _| {
            if let Some(win) = weak.upgrade() {
                win.choose_files();
            }
        });
        self.add_action(&action);
        self.accept_files();

        let root = stack.clone().upcast();
        let page = StartPage { stack, toasts, zone, title, menu, no_video, nearby_videos, nearby_subtitles };
        let _ = self.imp().start_page.set(page);
        root
    }

    /// Call after a file was opened or closed.
    pub(super) fn files_changed(&self) {
        let Some(page) = self.start_page() else { return };
        let imp = self.imp();
        let start = self.is_at_start();
        page.stack.set_visible_child_name(if start { "start" } else { "window" });
        // F10 opens the menu that is seen
        page.menu.set_primary(start);
        if let Some(ref menu) = *imp.menu_button.borrow() {
            menu.set_primary(!start);
        }
        if let Some(ref action) = *imp.close_video_action.borrow() {
            action.set_enabled(!start);
        }
        if let Some(find) = self.lookup_action("find-subtitles").and_downcast::<gio::SimpleAction>() {
            find.set_enabled(!start);
        }
        page.no_video.set_visible(!self.has_open_video());

        // Likely files for the place that is empty
        for list in [&page.nearby_videos, &page.nearby_subtitles] {
            list.set_visible(false);
        }
        let video = imp.current_video_path_thumb.borrow().clone().map(PathBuf::from);
        let subtitle = imp.subtitle_path.borrow().clone();
        if let (Some(open), None) | (None, Some(open)) = (video, subtitle) {
            let weak = self.downgrade();
            glib::spawn_future_local(async move {
                let of = open.clone();
                let found = gio::spawn_blocking(move || pairing::nearby(&of)).await.unwrap_or_default();
                if let Some(win) = weak.upgrade() {
                    win.show_nearby(&open, &found);
                }
            });
        }
    }

    fn show_nearby(&self, open: &Path, found: &[PathBuf]) {
        let Some(page) = self.start_page() else { return };
        let imp = self.imp();
        let video = imp.current_video_path_thumb.borrow().clone().map(PathBuf::from);
        let subtitle = imp.subtitle_path.borrow().clone();
        // Meanwhile something else was opened
        let list = match (video.as_deref(), subtitle.as_deref()) {
            (Some(v), None) if v == open => &page.nearby_subtitles,
            (None, Some(s)) if s == open => &page.nearby_videos,
            _ => return,
        };
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }
        list.append(&gtk::Label::builder().label("In the same folder").css_classes(["dim-label", "caption"]).build());
        // The smallest place for the video has room for two
        let most = if video.is_none() { 2 } else { pairing::MAX_NEARBY };
        for file in found.iter().take(most) {
            let name = gtk::Label::builder()
                .label(file.file_name().unwrap_or_default().to_string_lossy())
                .ellipsize(gtk::pango::EllipsizeMode::Middle)
                .max_width_chars(38)
                .build();
            let btn = gtk::Button::builder()
                .child(&name)
                .tooltip_text(format!("Open {}", file.display()))
                .halign(gtk::Align::Center)
                .css_classes(["nearby-file"])
                .build();
            let (weak, file) = (self.downgrade(), file.clone());
            btn.connect_clicked(move |_| {
                if let Some(win) = weak.upgrade() {
                    win.open_files(vec![file.clone()]);
                }
            });
            list.append(&btn);
        }
        list.set_visible(!found.is_empty());
    }

    /// Opens what the user gave: a video, a subtitle or both. Out of more files, those
    /// that belong together.
    pub fn open_files(&self, files: Vec<PathBuf>) {
        let (video, subtitle) = pairing::best_pair(&files);
        let video = video.or_else(|| files.iter().find(|f| is_video(f)).cloned());
        let opened = usize::from(video.is_some()) + usize::from(subtitle.is_some());
        match (video, subtitle) {
            (Some(video), Some(subtitle)) => self.open_pair(video, subtitle),
            (Some(video), None) => self.open_video(video),
            (None, Some(subtitle)) => self.open_subtitle(subtitle),
            (None, None) => {
                if !files.is_empty() {
                    self.show_toast("Not a video or a subtitle that gSubtitler can open");
                }
                return;
            }
        }
        if files.len() > opened {
            self.show_toast("One video and one subtitle can be open at a time");
        }
    }

    /// Video and subtitle in one dialog, also both at once.
    fn choose_files(&self) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Videos and Subtitles"));
        for ext in crate::utils::video_extensions().iter().chain(&gsubtitler_core::subfile::SUBTITLE_EXTENSIONS) {
            filter.add_suffix(ext);
        }
        let all = gtk::FileFilter::new();
        all.set_name(Some("All Files"));
        all.add_pattern("*");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        filters.append(&all);
        let dialog = gtk::FileDialog::builder().title("Open a Video, a Subtitle or Both").filters(&filters).build();
        let weak = self.downgrade();
        dialog.open_multiple(Some(self), gio::Cancellable::NONE, move |result| {
            let (Some(win), Ok(files)) = (weak.upgrade(), result) else { return };
            win.open_files(files.iter::<gio::File>().flatten().filter_map(|f| f.path()).collect());
        });
    }

    /// Files can be dropped anywhere; the place they go to is marked.
    fn accept_files(&self) {
        let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        // The names are known before the drop
        target.set_preload(true);
        let weak = self.downgrade();
        target.connect_accept(move |_, drop| {
            let free = weak.upgrade().is_some_and(|win| win.visible_dialog().is_none());
            free && drop.formats().contains_type(gdk::FileList::static_type())
        });
        let weak = self.downgrade();
        target.connect_value_notify(move |target| {
            if let Some(win) = weak.upgrade() {
                win.mark_drop(Kinds::of(&paths(target.value())));
            }
        });
        let weak = self.downgrade();
        target.connect_leave(move |_| {
            if let Some(win) = weak.upgrade() {
                win.mark_drop(Kinds::default());
            }
        });
        let weak = self.downgrade();
        target.connect_drop(move |_, value, _, _| {
            let Some(win) = weak.upgrade() else { return false };
            win.mark_drop(Kinds::default());
            let files = paths(Some(value.clone()));
            let any = !files.is_empty();
            // After the drop is finished: a question may follow
            glib::idle_add_local_once(move || win.open_files(files));
            any
        });
        self.add_controller(target);
    }

    fn mark_drop(&self, kinds: Kinds) {
        let (Some(page), imp) = (self.start_page(), self.imp()) else { return };
        let start = self.is_at_start();
        set_drop_class(&page.zone, start && (kinds.video || kinds.subtitle));
        page.title.set_label(match (kinds.video, kinds.subtitle) {
            (true, true) => "Release to Open Both",
            (true, false) => "Release to Open the Video",
            (false, true) => "Release to Open the Subtitle",
            (false, false) => TITLE,
        });
        set_drop_class(&page.no_video, kinds.video);
        if let Some(ref video) = *imp.gl_area.borrow() {
            set_drop_class(video, kinds.video);
        }
        if let Some(ref lines) = *imp.subtitle_frame.borrow() {
            set_drop_class(lines, kinds.subtitle);
        }
        if let Some(ref name) = *imp.subtitle_file_bar.borrow() {
            set_drop_class(name, kinds.subtitle);
        }
    }

    /// Short message over what is seen now.
    pub(super) fn show_toast(&self, message: &str) {
        let toast = adw::Toast::builder().title(message).timeout(3).build();
        match self.start_page() {
            Some(page) if self.is_at_start() => page.toasts.add_toast(toast),
            _ => {
                if let Some(ref overlay) = *self.imp().toast_overlay.borrow() {
                    overlay.add_toast(toast);
                }
            }
        }
    }
}

/// In place of the video, in the look of the empty list.
fn no_video() -> (gtk::Box, gtk::Box) {
    let text = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .vexpand(true)
        .build();
    text.append(&icon("video-x-generic-symbolic", 32, "dim-label"));
    text.append(&gtk::Label::builder().label("Drag video file here").css_classes(["title-4"]).build());
    text.append(&gtk::Label::builder().label("or").css_classes(["dim-label"]).build());
    text.append(
        &gtk::Button::builder()
            .label("Choose file")
            .action_name("win.open-video")
            .halign(gtk::Align::Center)
            .width_request(166)
            .css_classes(["suggested-action", "soft"])
            .build(),
    );
    let nearby = nearby_box();
    text.append(&nearby);
    let area = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .css_classes(["subtitle-drop-area", "no-video"])
        .build();
    area.append(&text);
    (area, nearby)
}
