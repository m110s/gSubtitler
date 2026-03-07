use adw::prelude::*;
use adw::subclass::prelude::*;
use glib::subclass::prelude::{ObjectImpl, ObjectSubclass};
use gtk::subclass::prelude::{ApplicationWindowImpl, WidgetImpl, WindowImpl};
use std::cell::RefCell;

#[derive(Debug, Default)]
pub struct GSubtitlerWindow {
    // Layout
    pub overlay_split_view: RefCell<Option<adw::OverlaySplitView>>,
    pub inner_split_view: RefCell<Option<adw::NavigationSplitView>>,
    pub toast_overlay: RefCell<Option<adw::ToastOverlay>>,

    // Header bars
    pub content_header: RefCell<Option<adw::HeaderBar>>,
    pub subtitle_header: RefCell<Option<adw::HeaderBar>>,

    // Sidebar
    pub add_button: RefCell<Option<gtk::MenuButton>>,
    pub menu_button: RefCell<Option<gtk::MenuButton>>,
    pub recent_files_list: RefCell<Option<gtk::ListBox>>,
    pub toggle_sidebar_button: RefCell<Option<gtk::Button>>,

    // Content header widgets
    pub content_title: RefCell<Option<adw::WindowTitle>>,

    // Video
    pub mpv_container: RefCell<Option<gtk::Box>>,

    // Video status bar
    pub video_status_label: RefCell<Option<gtk::Label>>,
    pub video_codec_label: RefCell<Option<gtk::Label>>,

    // Subtitle panel
    pub subtitle_toolbar: RefCell<Option<adw::ToolbarView>>,
    pub subtitle_title_label: RefCell<Option<gtk::Label>>,
    pub subtitle_scrolled: RefCell<Option<gtk::ScrolledWindow>>,
    pub subtitle_content_box: RefCell<Option<gtk::Box>>,
    pub subtitle_count_label: RefCell<Option<gtk::Label>>,
    pub subtitle_encoding_label: RefCell<Option<gtk::Label>>,

    // Subtitle file bar
    pub subtitle_file_bar: RefCell<Option<gtk::Box>>,
    pub subtitle_file_name_label: RefCell<Option<gtk::Label>>,

    // Subtitle data
    pub subtitle_entries: RefCell<Vec<crate::utils::SubtitleEntry>>,
    pub subtitle_list_box: RefCell<Option<gtk::ListBox>>,
}

#[glib::object_subclass]
impl ObjectSubclass for GSubtitlerWindow {
    const NAME: &'static str = "GSubtitlerWindow";
    type Type = super::GSubtitlerWindow;
    type ParentType = adw::ApplicationWindow;
}

impl ObjectImpl for GSubtitlerWindow {
    fn constructed(&self) {
        self.parent_constructed();

        let obj = self.obj();

        // Load UI from resource
        let builder = gtk::Builder::from_resource("/com/gsubtitler/GSubtitler/ui/window.ui");

        // Set OverlaySplitView as window content
        if let Some(split) = builder.object::<adw::OverlaySplitView>("overlay_split_view") {
            obj.set_content(Some(&split));
            self.overlay_split_view.replace(Some(split));
        }

        // --- Layout widgets ---

        if let Some(split) = builder.object::<adw::NavigationSplitView>("inner_split_view") {
            self.inner_split_view.replace(Some(split));
        }

        if let Some(toast) = builder.object::<adw::ToastOverlay>("toast_overlay") {
            self.toast_overlay.replace(Some(toast));
        }

        if let Some(title) = builder.object::<adw::WindowTitle>("content_title") {
            self.content_title.replace(Some(title));
        }

        // --- Header bars ---

        if let Some(ch) = builder.object::<adw::HeaderBar>("content_header") {
            self.content_header.replace(Some(ch));
        }

        if let Some(sh) = builder.object::<adw::HeaderBar>("subtitle_header") {
            self.subtitle_header.replace(Some(sh));
        }

        // --- Video status bar ---

        if let Some(label) = builder.object::<gtk::Label>("video_status_label") {
            self.video_status_label.replace(Some(label));
        }

        if let Some(label) = builder.object::<gtk::Label>("video_codec_label") {
            self.video_codec_label.replace(Some(label));
        }

        // --- Subtitle panel ---

        if let Some(toolbar) = builder.object::<adw::ToolbarView>("subtitle_toolbar") {
            self.subtitle_toolbar.replace(Some(toolbar));
        }

        if let Some(label) = builder.object::<gtk::Label>("subtitle_title_label") {
            self.subtitle_title_label.replace(Some(label));
        }

        if let Some(scrolled) = builder.object::<gtk::ScrolledWindow>("subtitle_scrolled") {
            self.subtitle_scrolled.replace(Some(scrolled));
        }

        // --- Subtitle file bar (shown after subtitle loaded, also DnD target) ---

        if let Some(bar) = builder.object::<gtk::Box>("subtitle_file_bar") {
            let drop_target =
                gtk::DropTarget::new(gio::File::static_type(), gtk::gdk::DragAction::COPY);

            let bar_clone = bar.clone();
            drop_target.connect_enter(move |_, _, _| {
                bar_clone.add_css_class("drop-active");
                gtk::gdk::DragAction::COPY
            });

            let bar_clone = bar.clone();
            drop_target.connect_leave(move |_| {
                bar_clone.remove_css_class("drop-active");
            });

            let window_weak = obj.downgrade();
            let bar_clone = bar.clone();
            drop_target.connect_drop(move |_, value, _, _| {
                bar_clone.remove_css_class("drop-active");
                if let Ok(file) = value.get::<gio::File>() {
                    if let Some(path) = file.path() {
                        if crate::utils::is_subtitle_file(&path) {
                            if let Some(window) = window_weak.upgrade() {
                                window.load_subtitle(&path.to_path_buf());
                                return true;
                            }
                        }
                    }
                }
                false
            });

            bar.add_controller(drop_target);
            self.subtitle_file_bar.replace(Some(bar));
        }

        if let Some(label) = builder.object::<gtk::Label>("subtitle_file_name_label") {
            self.subtitle_file_name_label.replace(Some(label));
        }

        if let Some(content_box) = builder.object::<gtk::Box>("subtitle_content_box") {
            // Setup DnD on subtitle area
            let drop_target =
                gtk::DropTarget::new(gio::File::static_type(), gtk::gdk::DragAction::COPY);

            let box_clone = content_box.clone();
            drop_target.connect_enter(move |_, _, _| {
                box_clone.add_css_class("drop-active");
                gtk::gdk::DragAction::COPY
            });

            let box_clone = content_box.clone();
            drop_target.connect_leave(move |_| {
                box_clone.remove_css_class("drop-active");
            });

            let window_weak = obj.downgrade();
            let box_clone = content_box.clone();
            drop_target.connect_drop(move |_, value, _, _| {
                box_clone.remove_css_class("drop-active");
                if let Ok(file) = value.get::<gio::File>() {
                    if let Some(path) = file.path() {
                        if crate::utils::is_subtitle_file(&path) {
                            if let Some(window) = window_weak.upgrade() {
                                window.load_subtitle(&path.to_path_buf());
                                return true;
                            }
                        }
                    }
                }
                false
            });

            content_box.add_controller(drop_target);
            self.subtitle_content_box.replace(Some(content_box));
        }

        // --- Subtitle status bar ---

        if let Some(label) = builder.object::<gtk::Label>("subtitle_count_label") {
            self.subtitle_count_label.replace(Some(label));
        }

        if let Some(label) = builder.object::<gtk::Label>("subtitle_encoding_label") {
            self.subtitle_encoding_label.replace(Some(label));
        }

        // --- Sidebar widgets ---

        if let Some(btn) = builder.object::<gtk::MenuButton>("add_button") {
            self.add_button.replace(Some(btn));
        }

        if let Some(btn) = builder.object::<gtk::MenuButton>("menu_button") {
            self.menu_button.replace(Some(btn));
        }

        if let Some(list) = builder.object::<gtk::ListBox>("recent_files_list") {
            self.recent_files_list.replace(Some(list));
        }

        // --- Toggle sidebar button ---

        if let Some(btn) = builder.object::<gtk::Button>("toggle_sidebar_button") {
            if let Some(ref split) = *self.overlay_split_view.borrow() {
                let split_clone = split.clone();
                btn.connect_clicked(move |_| {
                    let current = split_clone.shows_sidebar();
                    split_clone.set_show_sidebar(!current);
                });
            }
            self.toggle_sidebar_button.replace(Some(btn));
        }

        // --- Video (mpv container with DnD) ---

        if let Some(container) = builder.object::<gtk::Box>("mpv_container") {
            let drop_target =
                gtk::DropTarget::new(gio::File::static_type(), gtk::gdk::DragAction::COPY);

            let container_clone = container.clone();
            drop_target.connect_enter(move |_, _, _| {
                container_clone.add_css_class("drop-active");
                gtk::gdk::DragAction::COPY
            });

            let container_clone = container.clone();
            drop_target.connect_leave(move |_| {
                container_clone.remove_css_class("drop-active");
            });

            let window_weak = obj.downgrade();
            let container_clone = container.clone();
            drop_target.connect_drop(move |_, value, _, _| {
                container_clone.remove_css_class("drop-active");
                if let Ok(file) = value.get::<gio::File>() {
                    if let Some(path) = file.path() {
                        if crate::utils::is_video_file(&path) {
                            if let Some(window) = window_weak.upgrade() {
                                window.load_video(&path.to_path_buf());
                                return true;
                            }
                        }
                    }
                }
                false
            });

            container.add_controller(drop_target);
            self.mpv_container.replace(Some(container));
        }

        // Debug: log dimensions on resize
        {
            let overlay = self.overlay_split_view.borrow().clone();
            let inner = self.inner_split_view.borrow().clone();
            let video = builder.object::<adw::ToolbarView>("video_toolbar");
            let subtitle = builder.object::<adw::ToolbarView>("subtitle_toolbar");

            obj.connect_default_width_notify(move |win| {
                let win_w = win.width();
                let sidebar_w = overlay.as_ref().map(|s| s.width()).unwrap_or(0);
                let video_w = video.as_ref().map(|v| v.width()).unwrap_or(0);
                let sub_w = subtitle.as_ref().map(|s| s.width()).unwrap_or(0);
                let inner_w = inner.as_ref().map(|s| s.width()).unwrap_or(0);
                let content_area = video_w + sub_w;
                let video_pct = if content_area > 0 { video_w as f64 / content_area as f64 * 100.0 } else { 0.0 };
                let sub_pct = if content_area > 0 { sub_w as f64 / content_area as f64 * 100.0 } else { 0.0 };
                println!(
                    "[DEBUG] window={} sidebar={} inner={} video={} ({:.0}%) subtitle={} ({:.0}%)",
                    win_w, sidebar_w, inner_w, video_w, video_pct, sub_w, sub_pct
                );
            });
        }

        // Setup actions
        obj.setup_actions();
    }
}

impl WidgetImpl for GSubtitlerWindow {}
impl WindowImpl for GSubtitlerWindow {}
impl ApplicationWindowImpl for GSubtitlerWindow {}
impl AdwApplicationWindowImpl for GSubtitlerWindow {}
