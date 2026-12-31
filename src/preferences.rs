use adw::prelude::*;
use std::rc::Rc;
use std::cell::RefCell;

use crate::mpv_engine::player_wrapper::PlayerWrapper;
use crate::catalog_combo::CatalogKind;
use crate::settings::{AppSettings, ColorScheme, SETTINGS};

/// Build and present the preferences dialog.
/// `player` is used to apply settings to a running mpv instance immediately.
pub fn show_preferences(
    parent: &impl IsA<gtk::Widget>,
    player: Rc<RefCell<PlayerWrapper>>,
) {
    let dialog = adw::PreferencesDialog::new();
    dialog.set_title("Preferences");
    dialog.set_search_enabled(true);
    // Just wide enough for the page switcher to stay in the header bar
    // (with five pages, narrower than ~735 px moves it to a bottom bar)
    dialog.set_content_width(740);

    let settings = SETTINGS.lock().unwrap().clone();

    dialog.add(&build_general_page(&settings, &dialog));
    dialog.add(&build_video_page(&settings, player.clone()));
    let (subtitle_page, saveas_enc_row) = build_subtitle_page(&settings, player.clone());
    dialog.add(&subtitle_page);
    dialog.add(&build_audio_page(&settings));
    dialog.add(&build_languages_page(&dialog));

    // The encoding list can change on the Languages page while the dialog is open
    dialog.connect_visible_page_notify(move |_| {
        crate::catalog_combo::reload(&saveas_enc_row, CatalogKind::SubtitleEncoding);
    });
    // Main window: encoding menu, language label
    let parent_weak = parent.upcast_ref::<gtk::Widget>().downgrade();
    dialog.connect_closed(move |_| {
        if let Some(window) = parent_weak
            .upgrade()
            .and_downcast::<crate::window::GSubtitlerWindow>()
        {
            window.on_preferences_closed();
        }
    });

    dialog.present(Some(parent));
}

// ─── Languages ──────────────────────────────────────────────────────────────

/// Languages + encodings: ordered lists (order = order in menus and search
/// ranking, the first = default). Adding goes through a subpage with search.
fn build_languages_page(dialog: &adw::PreferencesDialog) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::builder()
        .title("Languages")
        .icon_name("preferences-desktop-locale-symbolic")
        .build();
    page.add(&crate::prefs_lists::create_sortable_group(
        dialog,
        CatalogKind::Language,
        "Languages",
        "Subtitles in these languages are searched on OpenSubtitles and Titlovi.com, \
         and results are sorted in this order. Drag to reorder.",
    ));
    page.add(&crate::prefs_lists::create_sortable_group(
        dialog,
        CatalogKind::SubtitleEncoding,
        "Subtitle Encodings",
        "Offered for subtitle files. Detection chooses among them; the first one wins \
         when it is not confident. Drag to reorder.",
    ));
    page
}

// ─── General ────────────────────────────────────────────────────────────────

fn build_general_page(settings: &AppSettings, dialog: &adw::PreferencesDialog) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::builder()
        .name("general")
        .title("General")
        .icon_name("applications-system-symbolic")
        .build();

    // ── Appearance ──────────────────────────────────────────────────────────
    let appearance_group = adw::PreferencesGroup::builder()
        .title("Appearance")
        .description("Customize the look and feel")
        .build();

    let theme = match settings.color_scheme {
        ColorScheme::Light => "light",
        ColorScheme::Auto => "auto",
        ColorScheme::Dark => "dark",
    };
    appearance_group.add(&crate::theme_picker::theme_picker(theme, |theme| {
        let scheme = match theme {
            "light" => ColorScheme::Light,
            "dark" => ColorScheme::Dark,
            _ => ColorScheme::Auto,
        };
        if let Ok(mut s) = SETTINGS.lock() {
            s.color_scheme = scheme;
            crate::ui_helpers::apply_color_scheme(&s);
            s.save();
        }
    }));
    page.add(&appearance_group);

    let prefs = dialog.downgrade();
    page.add(&crate::layout_picker::layout_group(move || {
        if let Some(prefs) = prefs.upgrade() {
            prefs.close();
        }
        if let Some(app) = gio::Application::default() {
            app.activate_action("restart", None);
        }
    }));

    // ── Interface ───────────────────────────────────────────────────────────
    let interface_group = adw::PreferencesGroup::builder()
        .title("Interface")
        .description("Application interface behavior")
        .build();

    let draggable_row = adw::SwitchRow::builder()
        .title("Make video area draggable")
        .subtitle("Left-click and drag video to move window (requires restart)")
        .active(settings.video_area_draggable)
        .build();

    draggable_row.connect_active_notify(|row| {
        if let Ok(mut s) = SETTINGS.lock() {
            s.video_area_draggable = row.is_active();
            s.save();
        }
    });

    interface_group.add(&draggable_row);

    let colors_row = adw::SwitchRow::builder()
        .title("Subtitle alignment colors")
        .subtitle("Mark the lines in the list with the colors of the film map")
        .active(settings.show_subtitle_colors)
        .build();

    colors_row.connect_active_notify(|row| {
        if let Ok(mut s) = SETTINGS.lock() {
            s.show_subtitle_colors = row.is_active();
            s.save();
        }
    });

    interface_group.add(&colors_row);

    let stats_adj = gtk::Adjustment::new(settings.stats_font_size as f64, 14.0, 26.0, 1.0, 2.0, 0.0);
    let stats_font_row = adw::SpinRow::builder()
        .title("Stats Font Size")
        .subtitle("Font size of the video stats overlay (requires restart)")
        .adjustment(&stats_adj)
        .digits(0)
        .build();

    stats_font_row.connect_value_notify(|row| {
        if let Ok(mut s) = SETTINGS.lock() {
            s.stats_font_size = row.value() as u32;
            s.save();
        }
    });

    interface_group.add(&stats_font_row);

    let recent_adj = gtk::Adjustment::new(settings.max_recent_files as f64, 5.0, 20.0, 1.0, 5.0, 0.0);
    let recent_row = adw::SpinRow::builder()
        .title("Max Recent Files")
        .subtitle("Maximum number of entries kept in the recent files list")
        .adjustment(&recent_adj)
        .digits(0)
        .build();

    recent_row.connect_value_notify(|row| {
        if let Ok(mut s) = SETTINGS.lock() {
            s.max_recent_files = row.value() as u32;
            s.save();
        }
    });

    interface_group.add(&recent_row);
    page.add(&interface_group);

    // ── QC ─────────────────────────────────────────────────────────────────
    let qc_group = adw::PreferencesGroup::builder()
        .title("Quality Check")
        .build();

    let chars_adj = gtk::Adjustment::new(settings.max_chars_per_line as f64, 39.0, 45.0, 1.0, 1.0, 0.0);
    let chars_row = adw::SpinRow::builder()
        .title("Max chars per line")
        .subtitle(&format!(
            "Lines exceeding this limit are flagged. Unfixable limit: {} chars",
            settings.max_chars_per_line + 3
        ))
        .adjustment(&chars_adj)
        .digits(0)
        .build();

    chars_row.connect_value_notify(|row| {
        let val = row.value() as u32;
        if let Ok(mut s) = SETTINGS.lock() {
            s.max_chars_per_line = val;
            s.save();
        }
        row.set_subtitle(&format!(
            "Lines exceeding this limit are flagged. Unfixable limit: {} chars",
            val + 3
        ));
    });

    qc_group.add(&chars_row);

    let min_dur_adj = gtk::Adjustment::new(settings.min_subtitle_duration_ms as f64, 1000.0, 1250.0, 50.0, 50.0, 0.0);
    let min_dur_row = adw::SpinRow::builder()
        .title("Min subtitle duration")
        .subtitle("Subtitles shorter than this are flagged (ms)")
        .adjustment(&min_dur_adj)
        .digits(0)
        .build();
    min_dur_row.connect_value_notify(|row| {
        let val = row.value() as u32;
        if let Ok(mut s) = SETTINGS.lock() {
            s.min_subtitle_duration_ms = val;
            s.save();
        }
    });
    qc_group.add(&min_dur_row);

    let max_dur_adj = gtk::Adjustment::new(settings.max_subtitle_duration_ms as f64, 5000.0, 8000.0, 500.0, 500.0, 0.0);
    let max_dur_row = adw::SpinRow::builder()
        .title("Max subtitle duration")
        .subtitle("Subtitles longer than this are flagged (ms)")
        .adjustment(&max_dur_adj)
        .digits(0)
        .build();
    max_dur_row.connect_value_notify(|row| {
        let val = row.value() as u32;
        if let Ok(mut s) = SETTINGS.lock() {
            s.max_subtitle_duration_ms = val;
            s.save();
        }
    });
    qc_group.add(&max_dur_row);

    page.add(&qc_group);

    // ── Rename panel default folder ──────────────────────────────────────────
    let rename_group = adw::PreferencesGroup::builder()
        .title("Rename Panel — Default Folder")
        .description("Fallback folder when no video or subtitle is loaded")
        .build();

    let cur_folder = settings.rename_default_folder.clone();
    let cur_folder_display = if cur_folder.is_empty() {
        "Not set (uses home)".to_string()
    } else {
        cur_folder.clone()
    };

    // Row 1: current folder path display
    let current_row = adw::ActionRow::new();
    current_row.set_activatable(false);

    let row_container = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row_container.set_hexpand(true);
    row_container.set_margin_end(16);

    let row_title = gtk::Label::new(Some("Current Default Folder"));
    row_title.set_halign(gtk::Align::Start);
    row_title.set_valign(gtk::Align::Center);
    row_title.set_size_request(160, -1);

    let path_label = gtk::Label::new(Some(&cur_folder_display));
    path_label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    path_label.set_tooltip_text(if cur_folder.is_empty() { None } else { Some(&cur_folder) });
    path_label.set_halign(gtk::Align::End);
    path_label.set_valign(gtk::Align::Center);
    path_label.set_hexpand(true);
    path_label.set_markup(&format!("<b>{}</b>", glib::markup_escape_text(&cur_folder_display)));

    row_container.append(&row_title);
    row_container.append(&path_label);
    current_row.set_child(Some(&row_container));
    current_row.set_size_request(-1, 54);

    // Row 2: choose button
    let button_row = adw::ActionRow::new();
    button_row.set_title("Change Default Folder");
    button_row.set_subtitle("Choose a different default folder");

    let choose_btn = gtk::Button::with_label("Choose Folder");
    choose_btn.add_css_class("suggested-action");
    choose_btn.set_valign(gtk::Align::Center);
    choose_btn.set_size_request(-1, 32);

    button_row.add_suffix(&choose_btn);

    rename_group.add(&current_row);
    rename_group.add(&button_row);

    {
        let path_label_c = path_label.clone();
        choose_btn.connect_clicked(move |btn| {
            let dialog = gtk::FileDialog::builder()
                .title("Choose default rename folder")
                .modal(true)
                .build();
            let cur = crate::settings::SETTINGS.lock().unwrap().rename_default_folder.clone();
            if !cur.is_empty() {
                dialog.set_initial_folder(Some(&gtk::gio::File::for_path(&cur)));
            }
            let window = btn.root().and_then(|r| r.downcast::<gtk::Window>().ok());
            let path_label_cc = path_label_c.clone();
            dialog.select_folder(window.as_ref(), None::<&gtk::gio::Cancellable>, move |result| {
                if let Ok(gfile) = result {
                    if let Some(path) = gfile.path() {
                        let p = path.to_string_lossy().to_string();
                        path_label_cc.set_markup(&format!("<b>{}</b>", glib::markup_escape_text(&p)));
                        path_label_cc.set_tooltip_text(Some(&p));
                        let mut s = crate::settings::SETTINGS.lock().unwrap();
                        s.rename_default_folder = p;
                        s.save();
                    }
                }
            });
        });
    }

    page.add(&rename_group);

    page
}

// ─── Video ──────────────────────────────────────────────────────────────────

fn build_video_page(
    settings: &AppSettings,
    player: Rc<RefCell<PlayerWrapper>>,
) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::builder()
        .name("video")
        .title("Video")
        .icon_name("video-display-symbolic")
        .build();

    // ── Decoding ────────────────────────────────────────────────────────────
    let decoding_group = adw::PreferencesGroup::builder()
        .title("Decoding")
        .description("Video decoding and GPU acceleration")
        .build();

    let hwdec_values = ["auto", "vaapi", "nvdec", "auto-copy", "vaapi-copy", "nvdec-copy", "no"];
    let hwdec_labels = [
        "Auto (direct)",
        "VAAPI — AMD/Intel (direct)",
        "NVDEC — NVIDIA (direct)",
        "Auto (copy)",
        "VAAPI — AMD/Intel (copy)",
        "NVDEC — NVIDIA (copy)",
        "Off",
    ];
    let hwdec_selected = hwdec_values
        .iter()
        .position(|&v| v == settings.hwdec)
        .unwrap_or(0) as u32;

    let hwdec_row = build_combo_row(
        "Hardware Decoding",
        "GPU-accelerated video decoding (hwdec)",
        &hwdec_labels,
        hwdec_selected,
    );

    {
        let player = player.clone();
        hwdec_row.connect_selected_notify(move |row| {
            let value = hwdec_values[row.selected() as usize];
            if let Ok(mut s) = SETTINGS.lock() {
                s.hwdec = value.to_string();
                s.save();
            }
            if let Ok(p) = player.try_borrow() {
                p.set_property_string("hwdec", value);
            }
        });
    }

    decoding_group.add(&hwdec_row);
    page.add(&decoding_group);

    // ── Playback ────────────────────────────────────────────────────────────
    let playback_group = adw::PreferencesGroup::builder()
        .title("Playback")
        .description("Video playback and rendering quality")
        .build();

    let vsync_values = ["display-resample", "audio", "display-vdrop"];
    let vsync_labels = ["Display Resample", "Audio", "Display VDrop"];
    let vsync_selected = vsync_values
        .iter()
        .position(|&v| v == settings.video_sync)
        .unwrap_or(0) as u32;

    let vsync_row = build_combo_row(
        "Video Sync",
        "Method for synchronizing video to display (video-sync)",
        &vsync_labels,
        vsync_selected,
    );

    {
        let player = player.clone();
        vsync_row.connect_selected_notify(move |row| {
            let value = vsync_values[row.selected() as usize];
            if let Ok(mut s) = SETTINGS.lock() {
                s.video_sync = value.to_string();
                s.save();
            }
            if let Ok(p) = player.try_borrow() {
                p.set_property_string("video-sync", value);
            }
        });
    }

    playback_group.add(&vsync_row);

    let scale_values = [
        "lanczos",
        "bilinear",
        "bicubic_fast",
        "spline16",
        "spline36",
        "spline64",
        "mitchell",
        "ewa_lanczos",
        "ewa_lanczossharp",
    ];
    let scale_labels = [
        "Lanczos (default, sharp)",
        "Bilinear (fast, soft)",
        "Bicubic Fast (fast, balanced)",
        "Spline16",
        "Spline36 (higher quality)",
        "Spline64 (highest spline)",
        "Mitchell (balanced)",
        "EWA Lanczos (high quality, slow)",
        "EWA Lanczos Sharp (sharpest, slow)",
    ];
    let scale_selected = scale_values
        .iter()
        .position(|&v| v == settings.scale)
        .unwrap_or(0) as u32;

    let scale_row = build_combo_row(
        "Upscale Algorithm",
        "Filter used when video is upscaled to display resolution (scale)",
        &scale_labels,
        scale_selected,
    );

    {
        let player = player.clone();
        scale_row.connect_selected_notify(move |row| {
            let value = scale_values[row.selected() as usize];
            if let Ok(mut s) = SETTINGS.lock() {
                s.scale = value.to_string();
                s.save();
            }
            if let Ok(p) = player.try_borrow() {
                p.set_property_string("scale", value);
            }
        });
    }

    playback_group.add(&scale_row);

    let delay_adj = gtk::Adjustment::new(
        settings.seek_preview_delay_ms as f64,
        0.0, 2000.0, 50.0, 100.0, 0.0,
    );
    let delay_row = adw::SpinRow::builder()
        .title("Seek Preview Delay")
        .subtitle("Milliseconds before thumbnail appears on seek bar hover (0 = instant)")
        .adjustment(&delay_adj)
        .build();
    delay_row.connect_changed(move |row| {
        let value = row.value() as u32;
        if let Ok(mut s) = SETTINGS.lock() {
            s.seek_preview_delay_ms = value;
            s.save();
        }
    });
    playback_group.add(&delay_row);

    let timing_adj = gtk::Adjustment::new(
        settings.video_timing_offset_ms as f64,
        0.0, 200.0, 10.0, 20.0, 0.0,
    );
    let timing_row = adw::SpinRow::builder()
        .title("Video Timing Offset")
        .subtitle("mpv pre-render buffer in ms. Default 60 (mpv default, absorbs render hitches). Set to 0 for smoother sidebar animation. Restart required.")
        .adjustment(&timing_adj)
        .build();
    timing_row.connect_changed(move |row| {
        let value = row.value() as u32;
        if let Ok(mut s) = SETTINGS.lock() {
            s.video_timing_offset_ms = value;
            s.save();
        }
    });
    playback_group.add(&timing_row);

    page.add(&playback_group);

    page
}

// ─── Subtitle ───────────────────────────────────────────────────────────────

fn build_subtitle_page(
    settings: &AppSettings,
    player: Rc<RefCell<PlayerWrapper>>,
) -> (adw::PreferencesPage, adw::ComboRow) {
    let page = adw::PreferencesPage::builder()
        .name("subtitle")
        .title("Subtitle")
        .icon_name("text-x-generic-symbolic")
        .build();

    // ── Font ────────────────────────────────────────────────────────────────
    let font_group = adw::PreferencesGroup::builder()
        .title("Font")
        .description("Subtitle font family and text style")
        .build();

    let font_families: Vec<String> = {
        let output = std::process::Command::new("fc-list")
            .args(["-f", "%{family[0]}\n"])
            .output();
        match output {
            Ok(out) => {
                let mut fonts: Vec<String> = String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .filter(|l| !l.is_empty())
                    .map(|l| l.to_string())
                    .collect();
                fonts.sort_unstable();
                fonts.dedup();
                fonts
            }
            Err(_) => vec!["Roboto".into(), "Sans".into(), "Serif".into(), "Monospace".into()],
        }
    };
    let font_labels: Vec<&str> = font_families.iter().map(|s| s.as_str()).collect();
    let font_model = gtk::StringList::new(&font_labels);
    let font_row = adw::ComboRow::builder()
        .title("Font")
        .subtitle("Font family for subtitle rendering (sub-font)")
        .model(&font_model)
        .build();
    let current_font = settings.sub_font.clone();
    font_row.set_selected(
        font_families.iter().position(|f| f == &current_font).unwrap_or(0) as u32,
    );

    {
        let player = player.clone();
        let font_families = font_families.clone();
        font_row.connect_selected_notify(move |row| {
            let idx = row.selected() as usize;
            if idx < font_families.len() {
                let value = font_families[idx].clone();
                if let Ok(mut s) = SETTINGS.lock() {
                    s.sub_font = value.clone();
                    s.save();
                }
                if let Ok(p) = player.try_borrow() {
                    p.set_property_string("sub-font", &value);
                }
            }
        });
    }

    font_group.add(&font_row);

    let size_adj = gtk::Adjustment::new(
        settings.sub_font_size as f64,
        8.0,
        100.0,
        1.0,
        5.0,
        0.0,
    );
    let size_row = adw::SpinRow::builder()
        .title("Font Size")
        .subtitle("Subtitle text size in pixels (sub-font-size)")
        .adjustment(&size_adj)
        .digits(0)
        .build();

    {
        let player = player.clone();
        size_row.connect_value_notify(move |row| {
            let value = row.value() as u32;
            if let Ok(mut s) = SETTINGS.lock() {
                s.sub_font_size = value;
                s.save();
            }
            if let Ok(p) = player.try_borrow() {
                p.set_property_string("sub-font-size", &value.to_string());
            }
        });
    }

    font_group.add(&size_row);

    // sub-scale (percent): multiplies Font Size for SRT/VTT and also scales ASS/SSA
    // dialogue — sub-font-size has no effect on ASS styles
    let scale_adj = gtk::Adjustment::new(settings.sub_scale as f64, 50.0, 200.0, 5.0, 10.0, 0.0);
    let scale_row = adw::SpinRow::builder()
        .title("Scale (%)")
        .subtitle("Subtitle scale factor, also for ASS/SSA (sub-scale)")
        .tooltip_text("100% = original size.\nSRT/VTT: multiplies Font Size.\nASS/SSA: scales dialogue (Font Size has no effect there); signs are left unchanged.")
        .adjustment(&scale_adj)
        .digits(0)
        .build();

    {
        let player = player.clone();
        scale_row.connect_value_notify(move |row| {
            let value = row.value().round() as u32;
            if let Ok(mut s) = SETTINGS.lock() {
                s.sub_scale = value;
                s.save();
            }
            if let Ok(p) = player.try_borrow() {
                p.set_property_string("sub-scale", &format!("{:.2}", value as f64 / 100.0));
            }
        });
    }

    font_group.add(&scale_row);

    let bold_row = adw::SwitchRow::builder()
        .title("Bold")
        .subtitle("Force bold style on all subtitles (sub-bold)")
        .active(settings.sub_bold)
        .build();

    {
        let player = player.clone();
        bold_row.connect_active_notify(move |row| {
            let value = row.is_active();
            if let Ok(mut s) = SETTINGS.lock() {
                s.sub_bold = value;
                s.save();
            }
            if let Ok(p) = player.try_borrow() {
                p.set_property_string("sub-bold", if value { "yes" } else { "no" });
            }
        });
    }

    font_group.add(&bold_row);

    let italic_row = adw::SwitchRow::builder()
        .title("Italic")
        .subtitle("Force italic style on all subtitles (sub-italic)")
        .active(settings.sub_italic)
        .build();

    {
        let player = player.clone();
        italic_row.connect_active_notify(move |row| {
            let value = row.is_active();
            if let Ok(mut s) = SETTINGS.lock() {
                s.sub_italic = value;
                s.save();
            }
            if let Ok(p) = player.try_borrow() {
                p.set_property_string("sub-italic", if value { "yes" } else { "no" });
            }
        });
    }

    font_group.add(&italic_row);
    page.add(&font_group);

    // ── Style ────────────────────────────────────────────────────────────────
    let style_group = adw::PreferencesGroup::builder()
        .title("Style")
        .description("Subtitle border, shadow and position")
        .build();

    let border_style_values = ["outline-and-shadow", "opaque-box", "background-box"];
    let border_style_labels = ["Outline & Shadow", "Opaque Box", "Background Box"];
    let border_style_selected = border_style_values
        .iter()
        .position(|&v| v == settings.sub_border_style)
        .unwrap_or(0) as u32;

    let border_style_row = build_combo_row(
        "Border Style",
        "How subtitle borders are rendered (sub-border-style)",
        &border_style_labels,
        border_style_selected,
    );

    {
        let player = player.clone();
        border_style_row.connect_selected_notify(move |row| {
            let value = border_style_values[row.selected() as usize];
            if let Ok(mut s) = SETTINGS.lock() {
                s.sub_border_style = value.to_string();
                s.save();
            }
            if let Ok(p) = player.try_borrow() {
                p.set_property_string("sub-border-style", value);
            }
        });
    }

    style_group.add(&border_style_row);

    let border_adj = gtk::Adjustment::new(settings.sub_border_size, 0.0, 10.0, 0.5, 1.0, 0.0);
    let border_row = adw::SpinRow::builder()
        .title("Border Size")
        .subtitle("Outline thickness around subtitle text (sub-border-size)")
        .adjustment(&border_adj)
        .digits(1)
        .build();

    {
        let player = player.clone();
        border_row.connect_value_notify(move |row| {
            let value = row.value();
            if let Ok(mut s) = SETTINGS.lock() {
                s.sub_border_size = value;
                s.save();
            }
            if let Ok(p) = player.try_borrow() {
                p.set_property_string("sub-border-size", &value.to_string());
            }
        });
    }

    style_group.add(&border_row);

    let shadow_adj =
        gtk::Adjustment::new(settings.sub_shadow_offset, 0.0, 5.0, 0.1, 0.5, 0.0);
    let shadow_row = adw::SpinRow::builder()
        .title("Shadow Offset")
        .subtitle("Shadow distance for readability (sub-shadow-offset)")
        .adjustment(&shadow_adj)
        .digits(1)
        .build();

    {
        let player = player.clone();
        shadow_row.connect_value_notify(move |row| {
            let value = row.value();
            if let Ok(mut s) = SETTINGS.lock() {
                s.sub_shadow_offset = value;
                s.save();
            }
            if let Ok(p) = player.try_borrow() {
                p.set_property_string("sub-shadow-offset", &value.to_string());
            }
        });
    }

    style_group.add(&shadow_row);

    let margin_adj =
        gtk::Adjustment::new(settings.sub_margin_y as f64, 0.0, 100.0, 1.0, 5.0, 0.0);
    let margin_row = adw::SpinRow::builder()
        .title("Bottom Margin")
        .subtitle("Distance from bottom edge in pixels (sub-margin-y)")
        .adjustment(&margin_adj)
        .digits(0)
        .build();

    {
        let player = player.clone();
        margin_row.connect_value_notify(move |row| {
            let value = row.value() as u32;
            if let Ok(mut s) = SETTINGS.lock() {
                s.sub_margin_y = value;
                s.save();
            }
            if let Ok(p) = player.try_borrow() {
                p.set_property_string("sub-margin-y", &value.to_string());
            }
        });
    }

    style_group.add(&margin_row);
    page.add(&style_group);

    // ── Save As defaults ───────────────────────────────────────────────────
    let saveas_group = adw::PreferencesGroup::builder()
        .title("Save As Defaults")
        .description("Default options shown in the Save As dialog")
        .build();

    let formats = ["SRT", "ASS", "SSA", "VTT", "SUB"];
    let fmt_selected = formats
        .iter()
        .position(|&f| f.to_lowercase() == settings.save_as_format)
        .unwrap_or(0) as u32;
    let fmt_model = gtk::StringList::new(&formats);
    let fmt_row = adw::ComboRow::builder()
        .title("Format")
        .model(&fmt_model)
        .selected(fmt_selected)
        .build();
    fmt_row.connect_selected_notify(|row| {
        let formats = ["srt", "ass", "ssa", "vtt", "sub"];
        let value = formats[row.selected() as usize].to_string();
        if let Ok(mut s) = SETTINGS.lock() {
            s.save_as_format = value;
            s.save();
        }
    });
    saveas_group.add(&fmt_row);

    let enc_row = adw::ComboRow::builder()
        .title("Encoding")
        .subtitle("Choices come from Preferences › Languages")
        .build();
    crate::catalog_combo::setup(&enc_row, CatalogKind::SubtitleEncoding);
    crate::catalog_combo::select_id(&enc_row, &settings.save_as_encoding);
    enc_row.connect_selected_notify(|row| {
        if crate::catalog_combo::is_reloading() {
            return;
        }
        if let Some(value) = crate::catalog_combo::selected_id(row) {
            if let Ok(mut s) = SETTINGS.lock() {
                s.save_as_encoding = value;
                s.save();
            }
        }
    });
    saveas_group.add(&enc_row);

    let line_endings = ["LF (Unix/Linux)", "CRLF (Windows)", "CR (macOS classic)"];
    let le_values = ["LF", "CRLF", "CR"];
    let le_selected = le_values
        .iter()
        .position(|&e| e == settings.save_as_line_ending.as_str())
        .unwrap_or(1) as u32;
    let le_model = gtk::StringList::new(&line_endings);
    let le_row = adw::ComboRow::builder()
        .title("Line Ending")
        .model(&le_model)
        .selected(le_selected)
        .build();
    le_row.connect_selected_notify(|row| {
        let le_values = ["LF", "CRLF", "CR"];
        let value = le_values[row.selected() as usize].to_string();
        if let Ok(mut s) = SETTINGS.lock() {
            s.save_as_line_ending = value;
            s.save();
        }
    });
    saveas_group.add(&le_row);

    page.add(&saveas_group);

    // ── Download ─────────────────────────────────────────────────────────────
    let download_group = adw::PreferencesGroup::builder()
        .title("Download")
        .description("Downloaded subtitles are saved next to the video with the video's name and loaded right away")
        .build();
    let ask_overwrite_switch = adw::SwitchRow::builder()
        .title("Ask before replacing existing subtitle")
        .subtitle("When off, an existing subtitle with the same name is replaced automatically")
        .active(settings.download_ask_overwrite)
        .build();
    ask_overwrite_switch.connect_active_notify(|sw| {
        let active = sw.is_active();
        if let Ok(mut s) = SETTINGS.lock() {
            s.download_ask_overwrite = active;
            s.save();
        }
    });
    download_group.add(&ask_overwrite_switch);
    page.add(&download_group);

    // ── OpenSubtitles ──────────────────────────────────────────────────────
    let osub_group = adw::PreferencesGroup::builder()
        .title("OpenSubtitles")
        .description("API key for searching and downloading subtitles from opensubtitles.com")
        .build();

    let api_key_row = adw::EntryRow::builder()
        .title("API Key")
        .text(&settings.opensubtitles_api_key)
        .show_apply_button(true)
        .build();

    api_key_row.connect_apply(|row| {
        let key = row.text().to_string();
        if let Ok(mut s) = SETTINGS.lock() {
            s.opensubtitles_api_key = key;
            s.save();
        }
    });

    osub_group.add(&api_key_row);
    page.add(&osub_group);

    // ── OpenSubtitles — Filtering & sorting ───────────────────────────────────
    let osub_sort_group = adw::PreferencesGroup::builder()
        .title("OpenSubtitles — Filtering &amp; sorting")
        .description("Reduce noise from off-topic results and group by language")
        .build();

    // Filter by title (drop mismatches)
    let osub_filter_switch = adw::SwitchRow::builder()
        .title("Filter mismatched results")
        .subtitle("Drop subtitles whose title or year doesn't match the search (other episodes are always dropped)")
        .active(settings.opensub_filter_by_title)
        .build();
    osub_filter_switch.connect_active_notify(|sw| {
        let active = sw.is_active();
        if let Ok(mut s) = SETTINGS.lock() {
            s.opensub_filter_by_title = active;
            s.save();
        }
    });

    // Group by language
    let osub_lang_switch = adw::SwitchRow::builder()
        .title("Group by language")
        .subtitle("In the order from Preferences › Languages; off = best match first regardless of language")
        .active(settings.opensub_sort_by_lang)
        .build();
    osub_lang_switch.connect_active_notify(|sw| {
        let active = sw.is_active();
        if let Ok(mut s) = SETTINGS.lock() {
            s.opensub_sort_by_lang = active;
            s.save();
        }
    });

    osub_sort_group.add(&osub_filter_switch);
    osub_sort_group.add(&osub_lang_switch);
    page.add(&osub_sort_group);

    // ── Titlovi.com ────────────────────────────────────────────────────────────
    let titlovi_group = adw::PreferencesGroup::builder()
        .title("Titlovi.com")
        .description("Username and password for titlovi.com subtitle search and download")
        .build();

    let username_row = adw::EntryRow::builder()
        .title("Username")
        .text(&settings.titlovi_username)
        .show_apply_button(true)
        .build();

    username_row.connect_apply(|row| {
        let val = row.text().to_string();
        if let Ok(mut s) = SETTINGS.lock() {
            s.titlovi_username = val;
            // Clear cached token when credentials change
            s.titlovi_token = String::new();
            s.titlovi_token_expires = 0;
            s.save();
        }
    });

    let password_row = adw::PasswordEntryRow::builder()
        .title("Password")
        .text(&settings.titlovi_password)
        .show_apply_button(true)
        .build();

    password_row.connect_apply(|row| {
        let val = row.text().to_string();
        if let Ok(mut s) = SETTINGS.lock() {
            s.titlovi_password = val;
            s.titlovi_token = String::new();
            s.titlovi_token_expires = 0;
            s.save();
        }
    });

    titlovi_group.add(&username_row);
    titlovi_group.add(&password_row);
    page.add(&titlovi_group);

    // ── Titlovi.com — Sorting ─────────────────────────────────────────────────
    let sort_group = adw::PreferencesGroup::builder()
        .title("Titlovi.com — Result sorting")
        .description("Three priorities applied in order. Disable any to fall back to the next priority.")
        .build();

    // Sort 1: Season pack vs individual
    let sort1_switch = adw::SwitchRow::builder()
        .title("Group by type")
        .subtitle("Season packs and individual files are grouped separately")
        .active(settings.titlovi_sort1_enabled)
        .build();
    let sort1_combo = adw::ComboRow::builder()
        .title("Show first")
        .build();
    let sort1_model = gtk::StringList::new(&["Season pack first", "Individual episode/movie first"]);
    sort1_combo.set_model(Some(&sort1_model));
    sort1_combo.set_selected(if settings.titlovi_sort1_mode == "episode" { 1 } else { 0 });
    sort1_combo.set_sensitive(settings.titlovi_sort1_enabled);

    sort1_switch.connect_active_notify(glib::clone!(
        #[weak] sort1_combo,
        move |sw| {
            let active = sw.is_active();
            sort1_combo.set_sensitive(active);
            if let Ok(mut s) = SETTINGS.lock() {
                s.titlovi_sort1_enabled = active;
                s.save();
            }
        }
    ));
    sort1_combo.connect_selected_notify(|combo| {
        let mode = if combo.selected() == 1 { "episode" } else { "season_pack" };
        if let Ok(mut s) = SETTINGS.lock() {
            s.titlovi_sort1_mode = mode.to_string();
            s.save();
        }
    });

    // Sort 2: Language grouping
    let sort2_switch = adw::SwitchRow::builder()
        .title("Group by language")
        .subtitle("In the order from Preferences › Languages")
        .active(settings.titlovi_sort2_enabled)
        .build();
    sort2_switch.connect_active_notify(|sw| {
        let active = sw.is_active();
        if let Ok(mut s) = SETTINGS.lock() {
            s.titlovi_sort2_enabled = active;
            s.save();
        }
    });

    // Sort 3: Date / rating / downloads
    let sort3_switch = adw::SwitchRow::builder()
        .title("Sort within group")
        .subtitle("Final tiebreaker after type and language groupings")
        .active(settings.titlovi_sort3_enabled)
        .build();
    let sort3_combo = adw::ComboRow::builder()
        .title("Sort by")
        .build();
    let sort3_model = gtk::StringList::new(&["Newest first", "Highest rating", "Most downloads"]);
    sort3_combo.set_model(Some(&sort3_model));
    let sort3_idx = match settings.titlovi_sort3_mode.as_str() {
        "rating" => 1,
        "downloads" => 2,
        _ => 0,
    };
    sort3_combo.set_selected(sort3_idx);
    sort3_combo.set_sensitive(settings.titlovi_sort3_enabled);

    sort3_switch.connect_active_notify(glib::clone!(
        #[weak] sort3_combo,
        move |sw| {
            let active = sw.is_active();
            sort3_combo.set_sensitive(active);
            if let Ok(mut s) = SETTINGS.lock() {
                s.titlovi_sort3_enabled = active;
                s.save();
            }
        }
    ));
    sort3_combo.connect_selected_notify(|combo| {
        let mode = match combo.selected() {
            1 => "rating",
            2 => "downloads",
            _ => "date",
        };
        if let Ok(mut s) = SETTINGS.lock() {
            s.titlovi_sort3_mode = mode.to_string();
            s.save();
        }
    });

    sort_group.add(&sort1_switch);
    sort_group.add(&sort1_combo);
    sort_group.add(&sort2_switch);
    sort_group.add(&sort3_switch);
    sort_group.add(&sort3_combo);
    page.add(&sort_group);

    (page, enc_row)
}

// ─── Audio ───────────────────────────────────────────────────────────────────

fn build_audio_page(settings: &AppSettings) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::builder()
        .name("audio")
        .title("Audio")
        .icon_name("audio-x-generic-symbolic")
        .build();

    // ── Threads ───────────────────────────────────────────────────────────────
    let detected = crate::settings::DETECTED_THREADS
        .load(std::sync::atomic::Ordering::Relaxed);

    let threads_group = adw::PreferencesGroup::builder()
        .title("Processing Threads")
        .description(&format!("Detected CPU threads: {}", detected))
        .build();

    let auto_threads = settings.vad_threads == 0;

    let auto_row = adw::SwitchRow::builder()
        .title("Auto-detect threads")
        .subtitle(if auto_threads {
            format!("Using all {} detected threads", detected)
        } else {
            format!("Detected: {} threads", detected)
        })
        .active(auto_threads)
        .build();

    let manual_adj = gtk::Adjustment::new(
        if settings.vad_threads > 0 { settings.vad_threads as f64 } else { detected as f64 },
        1.0, 64.0, 1.0, 4.0, 0.0,
    );
    let manual_row = adw::SpinRow::builder()
        .title("Thread count")
        .subtitle("Number of threads for ffmpeg and RNNoise")
        .adjustment(&manual_adj)
        .digits(0)
        .sensitive(!auto_threads)
        .build();

    {
        let manual_row_ref = manual_row.clone();
        auto_row.connect_active_notify(move |row| {
            let is_auto = row.is_active();
            manual_row_ref.set_sensitive(!is_auto);
            if let Ok(mut s) = SETTINGS.lock() {
                s.vad_threads = if is_auto { 0 } else { manual_row_ref.value() as u32 };
                s.save();
            }
        });
    }

    manual_row.connect_value_notify(move |row| {
        if let Ok(mut s) = SETTINGS.lock() {
            if s.vad_threads > 0 {
                s.vad_threads = row.value() as u32;
                s.save();
            }
        }
    });

    threads_group.add(&auto_row);
    threads_group.add(&manual_row);
    page.add(&threads_group);

    // ── VAD ───────────────────────────────────────────────────────────────────
    let vad_group = adw::PreferencesGroup::builder()
        .title("Voice Activity Detection")
        .description("Silero VAD pipeline settings")
        .build();

    let rnnoise_row = adw::SwitchRow::builder()
        .title("RNNoise denoising")
        .subtitle("Denoise audio before Silero VAD — more accurate but ~2× slower")
        .active(settings.use_rnnoise)
        .build();

    rnnoise_row.connect_active_notify(move |row| {
        if let Ok(mut s) = SETTINGS.lock() {
            s.use_rnnoise = row.is_active();
            s.save();
        }
    });

    let auto_row = adw::SwitchRow::builder()
        .title("Analyze audio automatically")
        .subtitle("As soon as a video is open: the waveform, the film map and the sync results come on their own. Off: press Sync to Audio.")
        .active(settings.analyze_on_open)
        .build();
    auto_row.connect_active_notify(move |row| {
        if let Ok(mut s) = SETTINGS.lock() {
            s.analyze_on_open = row.is_active();
            s.save();
        }
    });

    vad_group.add(&auto_row);
    vad_group.add(&rnnoise_row);
    page.add(&vad_group);

    page
}

// ─── Helper ──────────────────────────────────────────────────────────────────

fn build_combo_row(
    title: &str,
    subtitle: &str,
    labels: &[&str],
    selected: u32,
) -> adw::ComboRow {
    let model = gtk::StringList::new(labels);
    adw::ComboRow::builder()
        .title(title)
        .subtitle(subtitle)
        .model(&model)
        .selected(selected)
        .build()
}
