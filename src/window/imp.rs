use adw::prelude::*;
use adw::subclass::prelude::*;
use glib::subclass::prelude::{ObjectImpl, ObjectSubclass};
use gtk::subclass::prelude::{ApplicationWindowImpl, WidgetImpl, WindowImpl};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::mpv_engine::player_wrapper::PlayerWrapper;

#[derive(Debug)]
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
    pub gl_area: RefCell<Option<gtk::GLArea>>,
    pub player: Rc<RefCell<PlayerWrapper>>,
    pub has_video: Rc<Cell<bool>>,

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

impl Default for GSubtitlerWindow {
    fn default() -> Self {
        Self {
            overlay_split_view: RefCell::new(None),
            inner_split_view: RefCell::new(None),
            toast_overlay: RefCell::new(None),
            content_header: RefCell::new(None),
            subtitle_header: RefCell::new(None),
            add_button: RefCell::new(None),
            menu_button: RefCell::new(None),
            recent_files_list: RefCell::new(None),
            toggle_sidebar_button: RefCell::new(None),
            content_title: RefCell::new(None),
            gl_area: RefCell::new(None),
            player: Rc::new(RefCell::new(PlayerWrapper::new())),
            has_video: Rc::new(Cell::new(false)),
            video_status_label: RefCell::new(None),
            video_codec_label: RefCell::new(None),
            subtitle_toolbar: RefCell::new(None),
            subtitle_title_label: RefCell::new(None),
            subtitle_scrolled: RefCell::new(None),
            subtitle_content_box: RefCell::new(None),
            subtitle_count_label: RefCell::new(None),
            subtitle_encoding_label: RefCell::new(None),
            subtitle_file_bar: RefCell::new(None),
            subtitle_file_name_label: RefCell::new(None),
            subtitle_entries: RefCell::new(Vec::new()),
            subtitle_list_box: RefCell::new(None),
        }
    }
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

        // --- GLArea (mpv video rendering) ---

        if let Some(gl_area) = builder.object::<gtk::GLArea>("gl_area") {
            // Setup DnD for video files
            let drop_target =
                gtk::DropTarget::new(gio::File::static_type(), gtk::gdk::DragAction::COPY);

            let gl_clone = gl_area.clone();
            drop_target.connect_enter(move |_, _, _| {
                gl_clone.add_css_class("drop-active");
                gtk::gdk::DragAction::COPY
            });

            let gl_clone = gl_area.clone();
            drop_target.connect_leave(move |_| {
                gl_clone.remove_css_class("drop-active");
            });

            let window_weak = obj.downgrade();
            let gl_clone = gl_area.clone();
            drop_target.connect_drop(move |_, value, _, _| {
                gl_clone.remove_css_class("drop-active");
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
            gl_area.add_controller(drop_target);

            // --- GLArea realize: initialize mpv + GL render context ---
            let player = self.player.clone();
            let realize_called = Rc::new(Cell::new(false));
            let needs_render = Arc::new(AtomicBool::new(false));
            let gl_area_weak = gl_area.downgrade();
            let needs_render_poll = needs_render.clone();

            gl_area.connect_realize({
                let player = player.clone();
                let realize_called = realize_called.clone();
                let needs_render = needs_render.clone();
                move |widget| {
                    if realize_called.get() {
                        return;
                    }
                    realize_called.set(true);

                    println!("GLArea realize - initializing MPV");
                    widget.make_current();

                    // Initialize MPV
                    let mut p = player.borrow_mut();
                    if let Err(e) = p.initialize() {
                        eprintln!("MPV init failed: {:?}", e);
                        return;
                    }

                    // Setup atomic flag for frame updates
                    let needs_render_cb = needs_render.clone();
                    p.get_mpv_wrapper_mut().set_update_callback(move || {
                        needs_render_cb.store(true, Ordering::Relaxed);
                    });

                    // Create GL render context
                    if let Err(e) = p.create_render_context() {
                        eprintln!("GL render context failed: {:?}", e);
                        return;
                    }

                    println!("MPV + GL initialized successfully");
                }
            });

            // Poll for new frames every 4ms (only when video is loaded)
            let has_video_poll = self.has_video.clone();
            glib::timeout_add_local(std::time::Duration::from_millis(4), move || {
                if has_video_poll.get() && needs_render_poll.swap(false, Ordering::Relaxed) {
                    if let Some(gl_area) = gl_area_weak.upgrade() {
                        gl_area.queue_render();
                    }
                }
                glib::ControlFlow::Continue
            });

            // --- GLArea render: draw frame ---
            let player_render = self.player.clone();
            let has_video_render = self.has_video.clone();
            gl_area.connect_render(move |widget, _context| {
                let width = widget.width();
                let height = widget.height();

                if width <= 0 || height <= 0 {
                    return glib::Propagation::Stop;
                }

                // Clear to black when no video
                if !has_video_render.get() {
                    unsafe {
                        gl::ClearColor(0.0, 0.0, 0.0, 1.0);
                        gl::Clear(gl::COLOR_BUFFER_BIT);
                    }
                    return glib::Propagation::Stop;
                }

                let scale = widget.scale_factor();
                let fb_width = width * scale;
                let fb_height = height * scale;

                match player_render.try_borrow_mut() {
                    Ok(mut p) => {
                        if p.has_render_context() {
                            let _ = p.render_opengl(widget, fb_width, fb_height);
                        }
                    }
                    Err(_) => {}
                }

                glib::Propagation::Stop
            });

            // --- GLArea resize: force render on resize ---
            let player_resize = self.player.clone();
            let gl_area_resize = gl_area.clone();
            gl_area.connect_resize(move |_, _, _| {
                if let Ok(mut p) = player_resize.try_borrow_mut() {
                    p.request_render();
                }
                gl_area_resize.queue_render();
            });

            self.gl_area.replace(Some(gl_area));
        }

        // Setup actions
        obj.setup_actions();
    }
}

impl WidgetImpl for GSubtitlerWindow {}
impl WindowImpl for GSubtitlerWindow {}
impl ApplicationWindowImpl for GSubtitlerWindow {}
impl AdwApplicationWindowImpl for GSubtitlerWindow {}
