mod imp;

use adw::prelude::*;
use glib::subclass::prelude::ObjectSubclassIsExt;
use gtk::{gio, glib};
use std::path::PathBuf;

use crate::utils;

glib::wrapper! {
    pub struct GSubtitlerWindow(ObjectSubclass<imp::GSubtitlerWindow>)
        @extends adw::ApplicationWindow, gtk::ApplicationWindow, gtk::Window, gtk::Widget,
        @implements gio::ActionGroup, gio::ActionMap, gtk::Accessible, gtk::Buildable,
                    gtk::ConstraintTarget, gtk::Native, gtk::Root, gtk::ShortcutManager;
}

impl GSubtitlerWindow {
    pub fn new(app: &adw::Application) -> Self {
        glib::Object::builder()
            .property("application", app)
            .property("default-width", 1400)
            .property("default-height", 900)
            .property("width-request", 1400)
            .property("height-request", 700)
            .build()
    }

    pub fn setup_actions(&self) {
        // Open Video action
        let open_video_action = gio::SimpleAction::new("open-video", None);
        let window_weak = self.downgrade();
        open_video_action.connect_activate(move |_, _| {
            if let Some(window) = window_weak.upgrade() {
                window.open_video_file();
            }
        });
        self.add_action(&open_video_action);

        // Open Subtitle action
        let open_subtitle_action = gio::SimpleAction::new("open-subtitle", None);
        let window_weak = self.downgrade();
        open_subtitle_action.connect_activate(move |_, _| {
            if let Some(window) = window_weak.upgrade() {
                window.open_subtitle_file();
            }
        });
        self.add_action(&open_subtitle_action);

        // Play/Pause action (stub)
        let play_action = gio::SimpleAction::new("play-pause", None);
        let window_weak = self.downgrade();
        play_action.connect_activate(move |_, _| {
            if let Some(window) = window_weak.upgrade() {
                window.toggle_playback();
            }
        });
        self.add_action(&play_action);
    }

    pub fn open_video_file(&self) {
        let dialog = gtk::FileDialog::new();
        dialog.set_title("Open Video");

        let video_filter = gtk::FileFilter::new();
        video_filter.set_name(Some("Video Files"));
        video_filter.add_mime_type("video/*");
        video_filter.add_pattern("*.mp4");
        video_filter.add_pattern("*.mkv");
        video_filter.add_pattern("*.avi");
        video_filter.add_pattern("*.mov");
        video_filter.add_pattern("*.webm");

        let all_filter = gtk::FileFilter::new();
        all_filter.set_name(Some("All Files"));
        all_filter.add_pattern("*");

        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&video_filter);
        filters.append(&all_filter);
        dialog.set_filters(Some(&filters));

        let window_weak = self.downgrade();
        dialog.open(
            Some(self),
            gio::Cancellable::NONE,
            move |result| {
                if let Some(window) = window_weak.upgrade() {
                    if let Ok(file) = result {
                        if let Some(path) = file.path() {
                            window.load_video(&path);
                        }
                    }
                }
            },
        );
    }

    pub fn open_subtitle_file(&self) {
        let dialog = gtk::FileDialog::new();
        dialog.set_title("Open Subtitle");

        let sub_filter = gtk::FileFilter::new();
        sub_filter.set_name(Some("Subtitle Files"));
        sub_filter.add_pattern("*.srt");
        sub_filter.add_pattern("*.sub");
        sub_filter.add_pattern("*.ass");
        sub_filter.add_pattern("*.ssa");
        sub_filter.add_pattern("*.vtt");

        let all_filter = gtk::FileFilter::new();
        all_filter.set_name(Some("All Files"));
        all_filter.add_pattern("*");

        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&sub_filter);
        filters.append(&all_filter);
        dialog.set_filters(Some(&filters));

        let window_weak = self.downgrade();
        dialog.open(
            Some(self),
            gio::Cancellable::NONE,
            move |result| {
                if let Some(window) = window_weak.upgrade() {
                    if let Ok(file) = result {
                        if let Some(path) = file.path() {
                            window.load_subtitle(&path);
                        }
                    }
                }
            },
        );
    }

    pub fn load_video(&self, path: &PathBuf) {
        let imp = self.imp();

        // Update content title
        if let Some(filename) = path.file_name() {
            if let Some(name) = filename.to_str() {
                if let Some(ref title) = *imp.content_title.borrow() {
                    title.set_title(name);
                    title.set_subtitle("");
                }
            }
        }

        // Update video status bar
        if let Some(ref label) = *imp.video_status_label.borrow() {
            if let Some(filename) = path.file_name() {
                if let Some(name) = filename.to_str() {
                    label.set_text(name);
                }
            }
        }
        if let Some(ref label) = *imp.video_codec_label.borrow() {
            if let Some(ext) = path.extension() {
                if let Some(ext_str) = ext.to_str() {
                    label.set_text(&ext_str.to_uppercase());
                }
            }
        }

        // Load video into mpv with 500ms delay for VAAPI stability
        let path_str = path.to_string_lossy().to_string();
        let player = imp.player.clone();
        let has_video = imp.has_video.clone();
        let toast_overlay = imp.toast_overlay.borrow().clone();
        let filename = path.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let sub_path = imp.subtitle_path.borrow().clone();

        glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || {
            match player.try_borrow_mut() {
                Ok(mut p) => {
                    if let Err(e) = p.load_file(&path_str) {
                        eprintln!("Failed to load video: {:?}", e);
                        if let Some(ref overlay) = toast_overlay {
                            let toast = adw::Toast::new(&format!("Failed to load video: {:?}", e));
                            toast.set_timeout(3);
                            overlay.add_toast(toast);
                        }
                        return;
                    }
                    has_video.set(true);
                    println!("Video loaded: {}", filename);

                    // Load subtitle into mpv if already loaded
                    if let Some(ref sp) = sub_path {
                        if let Some(sp_str) = sp.to_str() {
                            let _ = p.load_subtitle(sp_str);
                        }
                    }

                    if let Some(ref overlay) = toast_overlay {
                        let toast = adw::Toast::new(&format!("Loaded: {}", filename));
                        toast.set_timeout(3);
                        overlay.add_toast(toast);
                    }
                }
                Err(_) => {
                    eprintln!("Could not borrow player for video load");
                }
            }
        });

        // Auto-load matching subtitle if exists (guard against recursion)
        if !imp.auto_loading.get() {
            if let Some(sub_path) = Self::find_matching_subtitle(path) {
                println!("Auto-loading matching subtitle: {}", sub_path.display());
                imp.auto_loading.set(true);
                self.load_subtitle(&sub_path);
                imp.auto_loading.set(false);
            }
        }
    }

    fn load_subtitle(&self, path: &PathBuf) {
        let imp = self.imp();

        // Save subtitle path for later (e.g. after video loads)
        imp.subtitle_path.replace(Some(path.clone()));

        // Read file bytes
        let data = match std::fs::read(path) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("Failed to read subtitle file: {}", e);
                return;
            }
        };

        // Detect encoding and decode
        let encoding = utils::detect_encoding(&data).unwrap_or("UTF-8");
        let content = match utils::decode_bytes(&data, encoding) {
            Some(s) => s,
            None => {
                eprintln!("Failed to decode subtitle file");
                return;
            }
        };

        // Parse SRT
        let entries = utils::parse_srt(&content);

        // Populate subtitle box
        if let Some(ref content_box) = *imp.subtitle_content_box.borrow() {
            // Clear existing children
            while let Some(child) = content_box.first_child() {
                content_box.remove(&child);
            }

            // Switch from DnD empty state to content mode
            content_box.add_css_class("has-content");
            content_box.set_valign(gtk::Align::Fill);

            // Show subtitle file bar with filename
            if let Some(ref bar) = *imp.subtitle_file_bar.borrow() {
                bar.set_visible(true);
            }
            if let Some(ref label) = *imp.subtitle_file_name_label.borrow() {
                let filename = path.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Unknown".to_string());
                label.set_label(&filename);
            }

            let list_box = gtk::ListBox::new();
            list_box.set_selection_mode(gtk::SelectionMode::Single);
            list_box.add_css_class("boxed-list");

            // Keyboard shortcuts: F2 = edit, Delete = delete
            let key_controller = gtk::EventControllerKey::new();
            let window_weak = self.downgrade();
            key_controller.connect_key_pressed(move |_, keyval, _, _| {
                if let Some(window) = window_weak.upgrade() {
                    match keyval {
                        v if v == gtk::gdk::Key::F2 => {
                            window.edit_selected_subtitle();
                            return glib::Propagation::Stop;
                        }
                        v if v == gtk::gdk::Key::Delete => {
                            window.delete_selected_subtitle();
                            return glib::Propagation::Stop;
                        }
                        _ => {}
                    }
                }
                glib::Propagation::Proceed
            });
            list_box.add_controller(key_controller);

            // Double-click = seek video to subtitle start time
            let gesture_double = gtk::GestureClick::builder()
                .button(1)
                .build();
            gesture_double.set_propagation_phase(gtk::PropagationPhase::Bubble);
            let window_weak = self.downgrade();
            let list_box_weak = list_box.downgrade();
            gesture_double.connect_released(move |gesture, n_press, _, y| {
                if n_press == 2 {
                    if let Some(window) = window_weak.upgrade() {
                        if let Some(lb) = list_box_weak.upgrade() {
                            // Find the row under the cursor
                            if let Some(row) = lb.row_at_y(y as i32) {
                                let idx = row.index() as usize;
                                window.seek_to_subtitle(idx);
                            }
                        }
                    }
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                }
            });
            list_box.add_controller(gesture_double);

            // Right-click context menu
            let menu_model = gio::Menu::new();
            menu_model.append(Some("Set to Video"), Some("subtitle.set-to-video"));
            let section2 = gio::Menu::new();
            section2.append(Some("Edit"), Some("subtitle.edit"));
            menu_model.append_section(None, &section2);
            let section3 = gio::Menu::new();
            section3.append(Some("Delete"), Some("subtitle.delete"));
            menu_model.append_section(None, &section3);

            // Parent popover on content_box (not list_box) to prevent
            // GTK's focus-restore from scrolling the list when popover closes
            let popover = gtk::PopoverMenu::from_model(Some(&menu_model));
            popover.set_parent(content_box);
            popover.set_has_arrow(true);

            let gesture_right = gtk::GestureClick::builder()
                .button(3)
                .build();
            let popover_clone = popover.clone();
            let list_box_clone = list_box.clone();
            gesture_right.connect_released(move |_, _, x, y| {
                // Select the row under cursor
                if let Some(row) = list_box_clone.row_at_y(y as i32) {
                    list_box_clone.select_row(Some(&row));
                }
                popover_clone.set_pointing_to(Some(&gtk::gdk::Rectangle::new(
                    x as i32, y as i32, 1, 1,
                )));
                popover_clone.popup();
            });
            list_box.add_controller(gesture_right);

            // Register subtitle context menu actions
            let action_group = gio::SimpleActionGroup::new();

            let set_video_action = gio::SimpleAction::new("set-to-video", None);
            let window_weak = self.downgrade();
            set_video_action.connect_activate(move |_, _| {
                if let Some(window) = window_weak.upgrade() {
                    window.seek_selected_subtitle_to_video();
                }
            });
            action_group.add_action(&set_video_action);

            let edit_action = gio::SimpleAction::new("edit", None);
            let window_weak = self.downgrade();
            edit_action.connect_activate(move |_, _| {
                if let Some(window) = window_weak.upgrade() {
                    window.edit_selected_subtitle();
                }
            });
            action_group.add_action(&edit_action);

            let delete_action = gio::SimpleAction::new("delete", None);
            let window_weak = self.downgrade();
            delete_action.connect_activate(move |_, _| {
                if let Some(window) = window_weak.upgrade() {
                    window.delete_selected_subtitle();
                }
            });
            action_group.add_action(&delete_action);

            content_box.insert_action_group("subtitle", Some(&action_group));

            for entry in &entries {
                let clean_text = utils::strip_html_tags(&entry.text);
                let duration_ms = entry.end_ms.saturating_sub(entry.start_ms);

                let row_box = gtk::Box::builder()
                    .orientation(gtk::Orientation::Horizontal)
                    .spacing(8)
                    .margin_top(8)
                    .margin_bottom(8)
                    .margin_start(12)
                    .margin_end(12)
                    .build();

                // Index
                let index_label = gtk::Label::builder()
                    .label(&entry.index.to_string())
                    .css_classes(["dim-label", "caption", "monospace"])
                    .width_chars(4)
                    .valign(gtk::Align::Center)
                    .build();
                row_box.append(&index_label);

                // Content: text + time
                let content_box = gtk::Box::builder()
                    .orientation(gtk::Orientation::Vertical)
                    .spacing(2)
                    .hexpand(true)
                    .build();

                let text_label = gtk::Label::builder()
                    .label(&clean_text)
                    .wrap(true)
                    .wrap_mode(gtk::pango::WrapMode::WordChar)
                    .xalign(0.0)
                    .css_classes(Vec::<String>::new())
                    .build();
                content_box.append(&text_label);

                let time_label = gtk::Label::builder()
                    .label(&format!(
                        "{} → {}  ({})",
                        utils::format_srt_time(entry.start_ms),
                        utils::format_srt_time(entry.end_ms),
                        utils::format_duration_short(duration_ms),
                    ))
                    .css_classes(["dim-label"])
                    .xalign(0.0)
                    .build();
                content_box.append(&time_label);

                row_box.append(&content_box);
                list_box.append(&row_box);
            }

            content_box.append(&list_box);

            // Select first row and grab focus to prevent scroll jump on first popover use
            if let Some(first_row) = list_box.row_at_index(0) {
                list_box.select_row(Some(&first_row));
            }
            list_box.grab_focus();

            imp.subtitle_list_box.replace(Some(list_box));
        }

        // Store entries for editing
        imp.subtitle_entries.replace(entries.clone());

        // Clear subtitle header title when subtitle is loaded
        if let Some(ref label) = *imp.subtitle_title_label.borrow() {
            label.set_text("");
        }

        // Update footer status bar
        if let Some(ref label) = *imp.subtitle_count_label.borrow() {
            let count = entries.len();
            label.set_text(&format!("{} subtitle{}", count, if count == 1 { "" } else { "s" }));
        }
        if let Some(ref label) = *imp.subtitle_encoding_label.borrow() {
            label.set_text(encoding);
        }

        // Show toast
        if let Some(ref toast_overlay) = *imp.toast_overlay.borrow() {
            if let Some(filename) = path.file_name() {
                if let Some(name) = filename.to_str() {
                    let toast = adw::Toast::new(&format!(
                        "Loaded {} subtitles from {}",
                        entries.len(),
                        name
                    ));
                    toast.set_timeout(3);
                    toast_overlay.add_toast(toast);
                }
            }
        }

        // Load subtitle into mpv for on-screen display
        if imp.has_video.get() {
            if let Some(path_str) = path.to_str() {
                if let Ok(mut p) = imp.player.try_borrow_mut() {
                    let _ = p.load_subtitle(path_str);
                }
            }
        }

        // Auto-load matching video (guard against recursion)
        if !imp.auto_loading.get() {
            if let Some(video_path) = Self::find_matching_video(path) {
                println!("Auto-loading matching video: {}", video_path.display());
                imp.auto_loading.set(true);
                self.load_video(&video_path);
                imp.auto_loading.set(false);
            }
        }
    }

    fn edit_selected_subtitle(&self) {
        let imp = self.imp();

        // Find selected row index
        let list_box = imp.subtitle_list_box.borrow();
        let list_box = match list_box.as_ref() {
            Some(lb) => lb,
            None => return,
        };

        let selected_row = match list_box.selected_row() {
            Some(row) => row,
            None => return,
        };
        let idx = selected_row.index() as usize;

        let entries = imp.subtitle_entries.borrow();
        let entry = match entries.get(idx) {
            Some(e) => e.clone(),
            None => return,
        };
        drop(entries);

        // Build dialog
        let dialog = adw::Dialog::builder()
            .title(&format!("Edit Subtitle #{}", entry.index))
            .content_width(450)
            .content_height(400)
            .build();

        let toolbar_view = adw::ToolbarView::new();
        let header = adw::HeaderBar::new();
        toolbar_view.add_top_bar(&header);

        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(16)
            .margin_top(16)
            .margin_bottom(16)
            .margin_start(16)
            .margin_end(16)
            .build();

        // --- Text field ---
        let text_group = adw::PreferencesGroup::builder()
            .title("Text")
            .build();

        let text_view = gtk::TextView::builder()
            .wrap_mode(gtk::WrapMode::WordChar)
            .top_margin(8)
            .bottom_margin(8)
            .left_margin(8)
            .right_margin(8)
            .build();
        text_view.add_css_class("card");
        text_view.buffer().set_text(&utils::strip_html_tags(&entry.text));

        let text_scroll = gtk::ScrolledWindow::builder()
            .min_content_height(80)
            .max_content_height(150)
            .child(&text_view)
            .build();
        text_group.add(&text_scroll);
        content.append(&text_group);

        // --- Time fields ---
        let time_group = adw::PreferencesGroup::builder()
            .title("Timing")
            .build();

        let duration_ms = entry.end_ms.saturating_sub(entry.start_ms);

        let start_row = Self::create_time_row("Start", entry.start_ms);
        let end_row = Self::create_time_row("End", entry.end_ms);
        let duration_row = Self::create_time_row("Duration", duration_ms);

        Self::link_time_entries(&start_row, &end_row, &duration_row);

        time_group.add(&start_row);
        time_group.add(&end_row);
        time_group.add(&duration_row);
        content.append(&time_group);

        // --- Buttons ---
        let button_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(12)
            .margin_top(8)
            .build();

        let cancel_button = gtk::Button::builder()
            .label("Cancel")
            .hexpand(true)
            .build();

        let apply_button = gtk::Button::builder()
            .label("Apply")
            .css_classes(["suggested-action"])
            .hexpand(true)
            .build();

        let dialog_weak = dialog.downgrade();
        cancel_button.connect_clicked(move |_| {
            if let Some(d) = dialog_weak.upgrade() {
                d.close();
            }
        });

        let dialog_weak = dialog.downgrade();
        let window_weak = self.downgrade();
        let text_buffer = text_view.buffer();
        let start_row_c = start_row.clone();
        let end_row_c = end_row.clone();
        apply_button.connect_clicked(move |_| {
            if let Some(window) = window_weak.upgrade() {
                let new_text = text_buffer.text(
                    &text_buffer.start_iter(),
                    &text_buffer.end_iter(),
                    false,
                );
                let new_start = start_row_c.value() as u64;
                let new_end = end_row_c.value() as u64;

                // Update entry in stored data
                {
                    let mut entries = window.imp().subtitle_entries.borrow_mut();
                    if let Some(entry) = entries.get_mut(idx) {
                        entry.text = new_text.to_string();
                        entry.start_ms = new_start;
                        entry.end_ms = new_end;
                    }
                }

                // Refresh the row in the list
                window.refresh_subtitle_row(idx);

                // Update footer count (in case we want to show "modified" later)
            }
            if let Some(d) = dialog_weak.upgrade() {
                d.close();
            }
        });

        button_box.append(&cancel_button);
        button_box.append(&apply_button);
        content.append(&button_box);

        toolbar_view.set_content(Some(&content));
        dialog.set_child(Some(&toolbar_view));
        dialog.present(Some(self));
    }

    fn delete_selected_subtitle(&self) {
        let imp = self.imp();

        let list_box = imp.subtitle_list_box.borrow();
        let list_box = match list_box.as_ref() {
            Some(lb) => lb,
            None => return,
        };

        let selected_row = match list_box.selected_row() {
            Some(row) => row,
            None => return,
        };
        let idx = selected_row.index() as usize;

        // Remove from data
        {
            let mut entries = imp.subtitle_entries.borrow_mut();
            if idx < entries.len() {
                entries.remove(idx);
                // Re-index remaining entries
                for (i, entry) in entries.iter_mut().enumerate() {
                    entry.index = i as u32 + 1;
                }
            } else {
                return;
            }
        }

        // Remove row from ListBox
        list_box.remove(&selected_row);

        // Refresh remaining rows to update indices
        let remaining = imp.subtitle_entries.borrow().len();
        for i in idx..remaining {
            self.refresh_subtitle_row(i);
        }

        // Update footer count
        let entries = imp.subtitle_entries.borrow();
        if let Some(ref label) = *imp.subtitle_count_label.borrow() {
            let count = entries.len();
            label.set_text(&format!("{} subtitle{}", count, if count == 1 { "" } else { "s" }));
        }
    }

    fn seek_selected_subtitle_to_video(&self) {
        let imp = self.imp();
        let list_box = imp.subtitle_list_box.borrow();
        if let Some(ref lb) = *list_box {
            if let Some(row) = lb.selected_row() {
                self.seek_to_subtitle(row.index() as usize);
            }
        }
    }

    fn seek_to_subtitle(&self, idx: usize) {
        let imp = self.imp();
        if !imp.has_video.get() { return; }

        let entries = imp.subtitle_entries.borrow();
        if let Some(entry) = entries.get(idx) {
            let seconds = entry.start_ms as f64 / 1000.0;
            imp.pending_seek.set(Some(seconds));
        }
    }

    fn refresh_subtitle_row(&self, idx: usize) {
        let imp = self.imp();
        let entries = imp.subtitle_entries.borrow();
        let entry = match entries.get(idx) {
            Some(e) => e,
            None => return,
        };

        let list_box = imp.subtitle_list_box.borrow();
        let list_box = match list_box.as_ref() {
            Some(lb) => lb,
            None => return,
        };

        let row = match list_box.row_at_index(idx as i32) {
            Some(r) => r,
            None => return,
        };

        // Rebuild the row content
        let clean_text = utils::strip_html_tags(&entry.text);
        let duration_ms = entry.end_ms.saturating_sub(entry.start_ms);

        let row_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(12)
            .margin_end(12)
            .build();

        let index_label = gtk::Label::builder()
            .label(&entry.index.to_string())
            .css_classes(["dim-label", "caption", "monospace"])
            .width_chars(4)
            .valign(gtk::Align::Center)
            .build();
        row_box.append(&index_label);

        let content_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .build();

        let text_label = gtk::Label::builder()
            .label(&clean_text)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .xalign(0.0)
            .build();
        content_box.append(&text_label);

        let time_label = gtk::Label::builder()
            .label(&format!(
                "{} → {}  ({})",
                utils::format_srt_time(entry.start_ms),
                utils::format_srt_time(entry.end_ms),
                utils::format_duration_short(duration_ms),
            ))
            .css_classes(["dim-label"])
            .xalign(0.0)
            .build();
        content_box.append(&time_label);

        row_box.append(&content_box);

        // Replace row child
        row.set_child(Some(&row_box));
    }

    /// Create an AdwSpinRow for time editing with SRT format display.
    /// Value is in milliseconds internally, displayed as HH:MM:SS,mmm.
    fn create_time_row(title: &str, ms: u64) -> adw::SpinRow {
        let adjustment = gtk::Adjustment::new(
            ms as f64,       // value
            0.0,             // lower
            86400000.0,      // upper (24h in ms)
            100.0,           // step increment (100ms)
            1000.0,          // page increment (1s)
            0.0,             // page size
        );

        let row = adw::SpinRow::builder()
            .title(title)
            .adjustment(&adjustment)
            .numeric(false)
            .build();

        // Custom output: display ms as HH:MM:SS,mmm
        row.connect_output(|row| {
            let ms = row.value() as u64;
            row.set_text(&utils::format_srt_time(ms));
            true.into()
        });

        // Custom input: parse HH:MM:SS,mmm back to ms
        row.connect_input(|row| {
            let text = row.text();
            match utils::parse_srt_time(&text) {
                Some(ms) => Some(Ok(ms as f64)),
                None => None,
            }
        });

        row
    }

    /// Link start/end/duration SpinRows so changing one updates the others.
    fn link_time_entries(
        start_row: &adw::SpinRow,
        end_row: &adw::SpinRow,
        dur_row: &adw::SpinRow,
    ) {
        use std::cell::Cell;
        use std::rc::Rc;

        let updating = Rc::new(Cell::new(false));

        {
            let end_r = end_row.clone();
            let dur_r = dur_row.clone();
            let guard = updating.clone();
            start_row.connect_value_notify(move |row| {
                if guard.get() { return; }
                guard.set(true);
                dur_r.set_value((end_r.value() - row.value()).max(0.0));
                guard.set(false);
            });
        }
        {
            let start_r = start_row.clone();
            let dur_r = dur_row.clone();
            let guard = updating.clone();
            end_row.connect_value_notify(move |row| {
                if guard.get() { return; }
                guard.set(true);
                dur_r.set_value((row.value() - start_r.value()).max(0.0));
                guard.set(false);
            });
        }
        {
            let start_r = start_row.clone();
            let end_r = end_row.clone();
            let guard = updating.clone();
            dur_row.connect_value_notify(move |row| {
                if guard.get() { return; }
                guard.set(true);
                end_r.set_value(start_r.value() + row.value());
                guard.set(false);
            });
        }
    }

    /// Find a matching subtitle file for a video (same stem, subtitle extension)
    fn find_matching_subtitle(video_path: &PathBuf) -> Option<PathBuf> {
        let stem = video_path.file_stem()?;
        let parent = video_path.parent()?;
        for ext in &["srt", "sub", "ass", "ssa", "vtt"] {
            let candidate = parent.join(format!("{}.{}", stem.to_string_lossy(), ext));
            if candidate.exists() {
                return Some(candidate);
            }
        }
        None
    }

    /// Find a matching video file for a subtitle (same stem, video extension)
    fn find_matching_video(subtitle_path: &PathBuf) -> Option<PathBuf> {
        let stem = subtitle_path.file_stem()?;
        let parent = subtitle_path.parent()?;
        for ext in &["mkv", "mp4", "avi", "mov", "webm"] {
            let candidate = parent.join(format!("{}.{}", stem.to_string_lossy(), ext));
            if candidate.exists() {
                return Some(candidate);
            }
        }
        None
    }

    pub fn toggle_playback(&self) {
        let imp = self.imp();
        if !imp.has_video.get() { return; }
        if let Ok(mut p) = imp.player.try_borrow_mut() {
            if p.is_paused() {
                let _ = p.play();
            } else {
                let _ = p.pause();
            }
        }
    }
}
