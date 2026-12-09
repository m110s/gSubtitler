use adw::prelude::*;
use adw::subclass::prelude::*;
use glib::subclass::prelude::{ObjectImpl, ObjectSubclass};
use gtk::subclass::prelude::{ApplicationWindowImpl, WidgetImpl, WindowImpl};
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use crate::mpv_engine::player_wrapper::PlayerWrapper;

/// Starter for the waveform tick callback (Rc<dyn Fn()> with a Debug impl).
#[derive(Clone)]
pub struct WaveformTickStart(pub Rc<dyn Fn()>);

impl std::fmt::Debug for WaveformTickStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WaveformTickStart")
    }
}

#[derive(Debug)]
pub struct GSubtitlerWindow {
    // Layout
    pub log_split_view: RefCell<Option<adw::OverlaySplitView>>,
    pub rename_split_view: RefCell<Option<adw::OverlaySplitView>>,
    pub rename_panel: RefCell<Option<crate::rename_panel::RenamePanel>>,
    pub log_text_view: RefCell<Option<gtk::TextView>>,
    pub overlay_split_view: RefCell<Option<adw::OverlaySplitView>>,
    pub inner_split_view: RefCell<Option<adw::NavigationSplitView>>,
    pub toast_overlay: RefCell<Option<adw::ToastOverlay>>,

    // Header bars
    pub content_header: RefCell<Option<adw::HeaderBar>>,
    pub subtitle_header: RefCell<Option<adw::HeaderBar>>,

    // Sidebar
    pub log_button: RefCell<Option<gtk::Button>>,
    pub rename_button: RefCell<Option<gtk::Button>>,
    pub menu_button: RefCell<Option<gtk::MenuButton>>,
    pub toggle_sidebar_button: RefCell<Option<gtk::Button>>,
    pub encoding_combo_row: RefCell<Option<adw::ComboRow>>,
    pub inhibit_encoding_change: Cell<bool>,

    // Content header widgets
    pub content_title: RefCell<Option<adw::WindowTitle>>,
    pub info_button: RefCell<Option<gtk::Button>>,
    pub video_recent_btn: RefCell<Option<gtk::MenuButton>>,
    pub subtitle_recent_btn: RefCell<Option<gtk::MenuButton>>,

    // Video
    pub gl_area: RefCell<Option<gtk::GLArea>>,
    pub video_overlay: RefCell<Option<gtk::Overlay>>,
    pub player: Rc<RefCell<PlayerWrapper>>,
    pub has_video: Rc<Cell<bool>>,
    /// mpv emitted FILE_LOADED for the current video (sub-add works only after this)
    pub video_file_loaded: Cell<bool>,
    /// Video requested before mpv/GL was initialized (loaded right after GLArea realize)
    pub pending_video_load: RefCell<Option<String>>,
    pub auto_loading: Cell<bool>,

    // Volume OSD
    pub volume_osd_label: RefCell<Option<gtk::Label>>,
    pub current_volume: Rc<Cell<f64>>,
    pub volume_osd_version: Rc<Cell<u32>>,

    // Video status bar
    pub video_status_label: RefCell<Option<gtk::Label>>,
    pub video_codec_label: RefCell<Option<gtk::Label>>,
    /// "VAAPI" / "SW" next to the codec label (decoder in use)
    pub video_hwdec_label: RefCell<Option<gtk::Label>>,

    // Playback controls
    pub position_scale: RefCell<Option<gtk::Scale>>,
    pub play_pause_btn: RefCell<Option<gtk::Button>>,
    pub current_time_label: RefCell<Option<gtk::Label>>,
    pub duration_label: RefCell<Option<gtk::Label>>,
    pub seek_buttons: RefCell<Vec<gtk::Button>>,
    /// Seek throttle (see `request_seek`): latest requested position while the
    /// 50 ms throttle window is open, and whether that window is open.
    pub pending_seek: Rc<Cell<Option<f64>>>,
    pub seek_throttle_active: Cell<bool>,
    /// Starts the waveform tick callback if it isn't running (see `wake_waveform`)
    pub waveform_tick_start: RefCell<Option<WaveformTickStart>>,
    pub playback_controls_enabled: Rc<Cell<bool>>,

    // Subtitle panel
    pub subtitle_toolbar: RefCell<Option<adw::ToolbarView>>,
    pub subtitle_title_label: RefCell<Option<gtk::Label>>,
    pub subtitle_frame: RefCell<Option<gtk::Frame>>,
    pub subtitle_scrolled: RefCell<Option<gtk::ScrolledWindow>>,
    pub subtitle_content_box: RefCell<Option<gtk::Box>>,
    pub subtitle_empty_state: RefCell<Option<gtk::Box>>,
    pub subtitle_count_label: RefCell<Option<gtk::Label>>,
    pub subtitle_line_ending_label: RefCell<Option<gtk::Label>>,
    pub subtitle_encoding_label: RefCell<Option<gtk::Label>>,

    // Subtitle file bar
    pub subtitle_file_bar: RefCell<Option<gtk::Box>>,
    pub subtitle_file_name_label: RefCell<Option<gtk::Label>>,

    // Subtitle data
    pub subtitle_entries: RefCell<Vec<crate::utils::SubtitleEntry>>,
    pub subtitle_list_box: RefCell<Option<gtk::ListBox>>,
    pub subtitle_path: RefCell<Option<std::path::PathBuf>>,
    pub temp_subtitle_path: RefCell<Option<std::path::PathBuf>>,
    pub subtitle_encoding: RefCell<String>,
    pub subtitle_line_ending: RefCell<String>,

    // Pending subtitle to load into mpv after video is ready

    // Subtitle track selector
    pub subtitle_track_button: RefCell<Option<gtk::MenuButton>>,
    pub subtitle_track_box: RefCell<Option<gtk::Box>>,
    pub subtitle_tracks: Rc<RefCell<Vec<crate::mpv_engine::mpv_wrapper::SubtitleTrack>>>,

    // Audio track selector
    pub audio_track_button: RefCell<Option<gtk::MenuButton>>,
    pub audio_track_box: RefCell<Option<gtk::Box>>,
    pub audio_tracks: Rc<RefCell<Vec<crate::mpv_engine::mpv_wrapper::AudioTrack>>>,
    pub selected_audio_stream: Cell<usize>,

    // Seek preview thumbnail
    pub current_video_path_thumb: Rc<RefCell<Option<String>>>,

    // Sync controls (inline in subtitle rows)
    pub sync_points: RefCell<Vec<crate::utils::SyncPoint>>,
    pub double_clicked_row: Cell<Option<usize>>,
    pub remove_all_sync_btn: RefCell<Option<gtk::Button>>,
    pub apply_sync_btn: RefCell<Option<gtk::Button>>,
    pub sync_count_label: RefCell<Option<gtk::Label>>,
    pub sidebar_status_label: RefCell<Option<gtk::Label>>,
    pub sidebar_duration_label: RefCell<Option<gtk::Label>>,
    pub save_subtitle_btn: RefCell<Option<gtk::Button>>,
    pub subtitle_modified: Cell<bool>,

    // Menu actions
    pub save_action: RefCell<Option<gio::SimpleAction>>,
    pub save_as_action: RefCell<Option<gio::SimpleAction>>,
    pub close_video_action: RefCell<Option<gio::SimpleAction>>,

    // Sync mode: 0=simple, 1=waveform, 2=vad
    pub sync_mode: Rc<Cell<u8>>,
    pub sync_mode_simple_radio: RefCell<Option<gtk::CheckButton>>,
    pub sync_mode_waveform_radio: RefCell<Option<gtk::CheckButton>>,
    pub sync_mode_vad_radio: RefCell<Option<gtk::CheckButton>>,

    // Waveform
    pub waveform_drawing_area: RefCell<Option<gtk::DrawingArea>>,
    pub waveform_data: Arc<Mutex<Option<crate::waveform::WaveformData>>>,
    pub waveform_scroll_ms: Rc<Cell<f64>>,
    pub waveform_playhead_ms: Rc<Cell<f64>>,
    pub waveform_zoom_ms: Rc<Cell<f64>>, // visible window in ms (20_000–120_000)
    pub waveform_loading: Arc<std::sync::atomic::AtomicBool>,
    /// Audio analysis generation: bumped by every start and every reset (new video,
    /// close). A running analysis compares it to its own and, if stale, kills its
    /// ffmpeg, skips VAD and discards its result.
    pub waveform_generation: Arc<std::sync::atomic::AtomicU64>,
    pub waveform_spinner: RefCell<Option<adw::Spinner>>,
    pub waveform_done_icon: RefCell<Option<gtk::Image>>,
    pub waveform_area_spinner: RefCell<Option<adw::Spinner>>,
    pub waveform_subtitles: Rc<RefCell<Vec<(u64, u64)>>>, // (start_ms, end_ms)
    pub waveform_selected_idx: Rc<Cell<i32>>,             // -1 = none
    pub waveform_sub_drag_ms: Rc<Cell<f64>>,              // drag offset for selected sub marker
    pub waveform_drag_start_offset: Rc<Cell<f64>>,        // drag_offset at drag begin
    pub waveform_dragging: Rc<Cell<bool>>,                // true while DnD gesture is active
    pub waveform_analyze_btn: RefCell<Option<gtk::Button>>,
    pub vad_segments: Arc<Mutex<Option<Vec<crate::waveform::VadSegment>>>>,
    // VAD alignment scores per subtitle: 0=none, 1=good, 2=partial, 3=miss, 4=unknown
    pub vad_scores: Rc<RefCell<Vec<u8>>>,
    // External subtitle track ID in mpv (for replace-on-sync)
    pub ext_sub_track_id: Cell<Option<i64>>,
    // Whether VAD analysis has completed (shows colored indicators in subtitle list)
    pub vad_analysis_done: Rc<Cell<bool>>,
    // Auto sync (VAD correlation + FPS detection)
    pub auto_sync_list: RefCell<Option<gtk::ListBox>>,
    pub auto_sync_offset_row: RefCell<Option<adw::ActionRow>>,
    pub auto_sync_offset_radio: RefCell<Option<gtk::CheckButton>>,
    pub auto_sync_offset_value: RefCell<Option<gtk::Label>>,
    pub auto_sync_fps_row: RefCell<Option<adw::ActionRow>>,
    pub auto_sync_fps_radio: RefCell<Option<gtk::CheckButton>>,
    pub auto_sync_fps_value: RefCell<Option<gtk::Label>>,
    pub auto_sync_piecewise_row: RefCell<Option<adw::ActionRow>>,
    pub auto_sync_piecewise_radio: RefCell<Option<gtk::CheckButton>>,
    pub auto_sync_piecewise_value: RefCell<Option<gtk::Label>>,
    pub auto_sync_find_btn: RefCell<Option<gtk::Button>>,
    pub auto_sync_apply_btn: RefCell<Option<gtk::Button>>,
    // Detected results (stored for Apply)
    pub auto_sync_offset_ms: Cell<Option<i64>>,
    pub auto_sync_fps_result: RefCell<Option<crate::utils::FpsSyncResult>>,
    pub auto_sync_piecewise_result: RefCell<Option<crate::utils::PiecewiseResult>>,
    /// Bumped by reset_auto_sync(); a running Find drops its result when it changed.
    pub auto_sync_generation: Cell<u64>,

    // Subtitle search tab — source selector + shared UI
    pub sub_source_group: RefCell<Option<adw::ToggleGroup>>,
    /// 0 = OpenSubtitles, 1 = Titlovi.com
    pub sub_source: Cell<u8>,

    // OpenSubtitles tab
    pub osub_search_label: RefCell<Option<gtk::Label>>,
    pub osub_search_entry: RefCell<Option<gtk::Entry>>,
    pub osub_search_edit_btn: RefCell<Option<gtk::Button>>,
    pub sidebar_languages_label: RefCell<Option<gtk::Label>>,
    pub osub_search_btn: RefCell<Option<gtk::Button>>,
    pub osub_download_btn: RefCell<Option<gtk::Button>>,
    pub osub_results_list: RefCell<Option<gtk::ListBox>>,
    pub osub_status_label: RefCell<Option<gtk::Label>>,
    pub osub_results: RefCell<Vec<crate::opensubtitles::SubtitleResult>>,
    pub osub_video_hash: RefCell<Option<String>>,

    // Titlovi.com results
    pub titlovi_results: RefCell<Vec<crate::titlovi::TitloviResult>>,

    // QC badge in subtitle header
    pub qc_badge_label: RefCell<Option<gtk::Label>>,
    pub qc_filter_revealer: RefCell<Option<gtk::Revealer>>,
    pub qc_tab_dot: RefCell<Option<gtk::Box>>,
    /// Mali brojači grešaka u QC filter toggle-ima: (filter mode, label).
    pub qc_filter_count_labels: RefCell<Vec<(u8, gtk::Label)>>,
    // 0 = show all, 1 = overlaps only, 2 = line count only, 3 = char count only
    pub qc_filter_mode: Cell<u8>,

    // Invalid timestamps check
    pub invalid_ts_status_row: RefCell<Option<adw::ActionRow>>,
    pub invalid_ts_status_icon: RefCell<Option<gtk::Image>>,
    pub fix_invalid_ts_button: RefCell<Option<gtk::Button>>,

    // Overlap check
    pub overlap_status_row: RefCell<Option<adw::ActionRow>>,
    pub overlap_status_icon: RefCell<Option<gtk::Image>>,
    pub fix_overlap_button: RefCell<Option<gtk::Button>>,

    // Line count check
    pub line_count_status_row: RefCell<Option<adw::ActionRow>>,
    pub line_count_status_icon: RefCell<Option<gtk::Image>>,
    pub fix_line_count_button: RefCell<Option<gtk::Button>>,

    // Char count check
    pub char_count_status_row: RefCell<Option<adw::ActionRow>>,
    pub char_count_status_icon: RefCell<Option<gtk::Image>>,
    pub fix_char_count_button: RefCell<Option<gtk::Button>>,
    pub char_fix_applied: Cell<bool>,

    // Min duration check
    pub min_duration_status_row: RefCell<Option<adw::ActionRow>>,
    pub min_duration_status_icon: RefCell<Option<gtk::Image>>,
    pub fix_min_duration_button: RefCell<Option<gtk::Button>>,

    // Max duration check
    pub max_duration_status_row: RefCell<Option<adw::ActionRow>>,
    pub max_duration_status_icon: RefCell<Option<gtk::Image>>,
    pub fix_max_duration_button: RefCell<Option<gtk::Button>>,
}

impl Default for GSubtitlerWindow {
    fn default() -> Self {
        Self {
            log_split_view: RefCell::new(None),
            rename_split_view: RefCell::new(None),
            rename_panel: RefCell::new(None),
            log_text_view: RefCell::new(None),
            overlay_split_view: RefCell::new(None),
            inner_split_view: RefCell::new(None),
            toast_overlay: RefCell::new(None),
            content_header: RefCell::new(None),
            subtitle_header: RefCell::new(None),
            log_button: RefCell::new(None),
            rename_button: RefCell::new(None),
            menu_button: RefCell::new(None),
            toggle_sidebar_button: RefCell::new(None),
            encoding_combo_row: RefCell::new(None),
            inhibit_encoding_change: Cell::new(false),
            content_title: RefCell::new(None),
            info_button: RefCell::new(None),
            video_recent_btn: RefCell::new(None),
            subtitle_recent_btn: RefCell::new(None),
            gl_area: RefCell::new(None),
            video_overlay: RefCell::new(None),
            player: Rc::new(RefCell::new(PlayerWrapper::new())),
            has_video: Rc::new(Cell::new(false)),
            video_file_loaded: Cell::new(false),
            pending_video_load: RefCell::new(None),
            auto_loading: Cell::new(false),
            volume_osd_label: RefCell::new(None),
            current_volume: Rc::new(Cell::new(100.0)),
            volume_osd_version: Rc::new(Cell::new(0u32)),
            video_status_label: RefCell::new(None),
            video_codec_label: RefCell::new(None),
            video_hwdec_label: RefCell::new(None),
            position_scale: RefCell::new(None),
            play_pause_btn: RefCell::new(None),
            current_time_label: RefCell::new(None),
            duration_label: RefCell::new(None),
            seek_buttons: RefCell::new(Vec::new()),
            pending_seek: Rc::new(Cell::new(None)),
            seek_throttle_active: Cell::new(false),
            waveform_tick_start: RefCell::new(None),
            playback_controls_enabled: Rc::new(Cell::new(false)),
            subtitle_toolbar: RefCell::new(None),
            subtitle_title_label: RefCell::new(None),
            subtitle_frame: RefCell::new(None),
            subtitle_scrolled: RefCell::new(None),
            subtitle_content_box: RefCell::new(None),
            subtitle_empty_state: RefCell::new(None),
            subtitle_count_label: RefCell::new(None),
            subtitle_line_ending_label: RefCell::new(None),
            subtitle_encoding_label: RefCell::new(None),
            subtitle_file_bar: RefCell::new(None),
            subtitle_file_name_label: RefCell::new(None),
            subtitle_entries: RefCell::new(Vec::new()),
            subtitle_list_box: RefCell::new(None),
            subtitle_path: RefCell::new(None),
            temp_subtitle_path: RefCell::new(None),
            subtitle_encoding: RefCell::new("UTF-8".to_string()),
            subtitle_line_ending: RefCell::new("LF".to_string()),
            subtitle_track_button: RefCell::new(None),
            subtitle_track_box: RefCell::new(None),
            subtitle_tracks: Rc::new(RefCell::new(Vec::new())),
            audio_track_button: RefCell::new(None),
            audio_track_box: RefCell::new(None),
            audio_tracks: Rc::new(RefCell::new(Vec::new())),
            selected_audio_stream: Cell::new(0),
            current_video_path_thumb: Rc::new(RefCell::new(None)),
            sync_points: RefCell::new(Vec::new()),
            double_clicked_row: Cell::new(None),
            remove_all_sync_btn: RefCell::new(None),
            apply_sync_btn: RefCell::new(None),
            sync_count_label: RefCell::new(None),
            sidebar_status_label: RefCell::new(None),
            sidebar_duration_label: RefCell::new(None),
            save_subtitle_btn: RefCell::new(None),
            subtitle_modified: Cell::new(false),
            save_action: RefCell::new(None),
            save_as_action: RefCell::new(None),
            close_video_action: RefCell::new(None),
            sync_mode: Rc::new(Cell::new(0u8)),
            sync_mode_simple_radio: RefCell::new(None),
            sync_mode_waveform_radio: RefCell::new(None),
            sync_mode_vad_radio: RefCell::new(None),
            waveform_drawing_area: RefCell::new(None),
            waveform_data: Arc::new(Mutex::new(None)),
            waveform_scroll_ms: Rc::new(Cell::new(0.0)),
            waveform_playhead_ms: Rc::new(Cell::new(0.0)),
            waveform_zoom_ms: Rc::new(Cell::new(10_000.0)),
            waveform_loading: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            waveform_generation: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            waveform_spinner: RefCell::new(None),
            waveform_done_icon: RefCell::new(None),
            waveform_area_spinner: RefCell::new(None),
            waveform_subtitles: Rc::new(RefCell::new(Vec::new())),
            waveform_selected_idx: Rc::new(Cell::new(-1)),
            waveform_sub_drag_ms: Rc::new(Cell::new(0.0)),
            waveform_drag_start_offset: Rc::new(Cell::new(0.0)),
            waveform_dragging: Rc::new(Cell::new(false)),
            waveform_analyze_btn: RefCell::new(None),
            vad_segments: Arc::new(Mutex::new(None)),
            vad_scores: Rc::new(RefCell::new(Vec::new())),
            ext_sub_track_id: Cell::new(None),
            vad_analysis_done: Rc::new(Cell::new(false)),
            auto_sync_list: RefCell::new(None),
            auto_sync_offset_row: RefCell::new(None),
            auto_sync_offset_radio: RefCell::new(None),
            auto_sync_offset_value: RefCell::new(None),
            auto_sync_fps_row: RefCell::new(None),
            auto_sync_fps_radio: RefCell::new(None),
            auto_sync_fps_value: RefCell::new(None),
            auto_sync_piecewise_row: RefCell::new(None),
            auto_sync_generation: Cell::new(0),
            auto_sync_piecewise_radio: RefCell::new(None),
            auto_sync_piecewise_value: RefCell::new(None),
            auto_sync_find_btn: RefCell::new(None),
            auto_sync_apply_btn: RefCell::new(None),
            auto_sync_offset_ms: Cell::new(None),
            auto_sync_fps_result: RefCell::new(None),
            auto_sync_piecewise_result: RefCell::new(None),
            sub_source_group: RefCell::new(None),
            sub_source: Cell::new(1), // default: Titlovi.com
            osub_search_label: RefCell::new(None),
            osub_search_entry: RefCell::new(None),
            osub_search_edit_btn: RefCell::new(None),
            sidebar_languages_label: RefCell::new(None),
            osub_search_btn: RefCell::new(None),
            osub_download_btn: RefCell::new(None),
            osub_results_list: RefCell::new(None),
            osub_status_label: RefCell::new(None),
            osub_results: RefCell::new(Vec::new()),
            osub_video_hash: RefCell::new(None),
            titlovi_results: RefCell::new(Vec::new()),
            qc_badge_label: RefCell::new(None),
            qc_filter_revealer: RefCell::new(None),
            qc_tab_dot: RefCell::new(None),
            qc_filter_count_labels: RefCell::new(Vec::new()),
            qc_filter_mode: Cell::new(0),
            invalid_ts_status_row: RefCell::new(None),
            invalid_ts_status_icon: RefCell::new(None),
            fix_invalid_ts_button: RefCell::new(None),
            overlap_status_row: RefCell::new(None),
            overlap_status_icon: RefCell::new(None),
            fix_overlap_button: RefCell::new(None),
            line_count_status_row: RefCell::new(None),
            line_count_status_icon: RefCell::new(None),
            fix_line_count_button: RefCell::new(None),
            char_count_status_row: RefCell::new(None),
            char_count_status_icon: RefCell::new(None),
            fix_char_count_button: RefCell::new(None),
            char_fix_applied: Cell::new(false),
            min_duration_status_row: RefCell::new(None),
            min_duration_status_icon: RefCell::new(None),
            fix_min_duration_button: RefCell::new(None),
            max_duration_status_row: RefCell::new(None),
            max_duration_status_icon: RefCell::new(None),
            fix_max_duration_button: RefCell::new(None),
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
        let builder = gtk::Builder::from_resource("/io/github/m110s/gSubtitler/ui/window.ui");

        // Build log panel
        let (log_panel, log_tv) = crate::log_window::build_log_panel();
        crate::log_window::start_log_polling(&log_tv);
        self.log_text_view.replace(Some(log_tv));

        // Wrap existing UI in OverlaySplitViews: log + rename panels
        if let Some(split) = builder.object::<adw::OverlaySplitView>("overlay_split_view") {
            let log_split = adw::OverlaySplitView::builder()
                .sidebar_position(gtk::PackType::End)
                .show_sidebar(false)
                .collapsed(true)
                .min_sidebar_width(400.0)
                .max_sidebar_width(500.0)
                .sidebar(&log_panel)
                .content(&split)
                .build();

            // Build rename panel and wrap log_split in rename_split
            let rename_panel = crate::rename_panel::RenamePanel::build();
            let rename_split = adw::OverlaySplitView::builder()
                .sidebar_position(gtk::PackType::End)
                .show_sidebar(false)
                .collapsed(true)
                .min_sidebar_width(500.0)
                .max_sidebar_width(500.0)
                .sidebar(&rename_panel.widget)
                .content(&log_split)
                .build();

            // Subtitle-renamed callback: reload video (pulls new subtitle) or subtitle directly
            let obj_weak = obj.downgrade();
            crate::rename_panel::set_subtitles_renamed_callback(move |ops| {
                let Some(win) = obj_weak.upgrade() else { return };
                let imp = win.imp();

                let video_path = imp.current_video_path_thumb.borrow().clone();
                let subtitle_path = imp.subtitle_path.borrow().clone();

                if let Some(vp) = video_path {
                    // Video is loaded — reload it, it will auto-pull the renamed subtitle
                    let video_pb = std::path::PathBuf::from(vp);
                    let win2 = win.clone();
                    glib::idle_add_local_once(move || {
                        win2.load_video(&video_pb);
                    });
                } else if let Some(current_path) = subtitle_path {
                    // Only subtitle loaded — reload if it was renamed
                    for (from, to) in &ops {
                        if *from == current_path {
                            let to = to.clone();
                            let win2 = win.clone();
                            glib::idle_add_local_once(move || {
                                win2.load_subtitle_forced(&to, None);
                            });
                            break;
                        }
                    }
                }
            });

            obj.set_content(Some(&rename_split));
            self.rename_split_view.replace(Some(rename_split));
            self.rename_panel.replace(Some(rename_panel));
            self.log_split_view.replace(Some(log_split));
            self.overlay_split_view.replace(Some(split));
        }

        // --- Layout widgets ---

        if let Some(split) = builder.object::<adw::NavigationSplitView>("inner_split_view") {
            // Desni panel (titlovi) fiksne širine, nezavisne od levog sidebar-a.
            // Ranije: širina = sidebar-width-fraction × unutrašnji prostor, pa se pri
            // otvaranju/zatvaranju levog sidebar-a menjala na SVAKOM frejmu animacije
            // i lista (~1000 redova sa prelomom teksta) se ponovo merila → ~35 ms po
            // frejmu, animacija ~18 fps. Sada: fraction × (prozor − levi sidebar),
            // tj. ista širina kao kad je levi sidebar otvoren; prostor oslobođen
            // zatvaranjem levog sidebar-a dobija video. Računa se samo pri promeni
            // veličine prozora (GdkSurface::layout), ne tokom animacije.
            if let Some(outer) = builder.object::<adw::OverlaySplitView>("overlay_split_view") {
                let fraction = split.sidebar_width_fraction();
                let min_width = split.min_sidebar_width();
                let inner_weak = split.downgrade();
                let outer_weak = outer.downgrade();
                let update_pending = Rc::new(Cell::new(false));
                let update = Rc::new(move || {
                    let (Some(inner), Some(outer)) = (inner_weak.upgrade(), outer_weak.upgrade())
                    else {
                        return;
                    };
                    let total = outer.width() as f64;
                    if total <= 0.0 {
                        return;
                    }
                    let left = outer.max_sidebar_width();
                    let width = ((total - left) * fraction).round().max(min_width);
                    if (inner.max_sidebar_width() - width).abs() >= 1.0
                        || (inner.min_sidebar_width() - width).abs() >= 1.0
                    {
                        inner.set_min_sidebar_width(width);
                        inner.set_max_sidebar_width(width);
                    }
                });
                obj.connect_realize(move |win| {
                    let Some(surface) = win.surface() else { return };
                    let update = update.clone();
                    let update_pending = update_pending.clone();
                    surface.connect_layout(move |_, _, _| {
                        // Posle alokacije (idle), kad outer.width() već ima novu vrednost.
                        if update_pending.replace(true) {
                            return;
                        }
                        let update = update.clone();
                        let update_pending = update_pending.clone();
                        glib::idle_add_local_once(move || {
                            update_pending.set(false);
                            update();
                        });
                    });
                });
            }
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
            // Decoder badge right of the codec label: "VAAPI" (hw) / "SW" (software)
            if let Some(bar) = label.parent().and_downcast::<gtk::Box>() {
                let hw = gtk::Label::builder()
                    .valign(gtk::Align::Center)
                    .visible(false)
                    .css_classes(["caption", "monospace", "hwdec-badge"])
                    .build();
                bar.insert_child_after(&hw, Some(&label));
                self.video_hwdec_label.replace(Some(hw));
            }
            self.video_codec_label.replace(Some(label));
        }

        // --- Playback controls ---

        if let Some(scale) = builder.object::<gtk::Scale>("position_scale") {
            // connect_change_value only fires on user interaction (not programmatic set_value)
            let obj_weak = obj.downgrade();
            scale.connect_change_value(move |_, _, value| {
                if let Some(w) = obj_weak.upgrade() {
                    w.request_seek(value);
                }
                glib::Propagation::Proceed
            });

            // --- Seek preview popover (thumbnail on hover) ---
            let seek_popover = gtk::Popover::new();
            seek_popover.set_parent(&scale);
            seek_popover.set_position(gtk::PositionType::Top);
            seek_popover.set_autohide(false);
            seek_popover.set_can_focus(false);
            seek_popover.add_css_class("seek-preview-popover");

            let popover_content = gtk::Box::new(gtk::Orientation::Vertical, 4);
            let popover_image = gtk::Picture::new();
            popover_image.set_size_request(256, 144);
            let popover_label = gtk::Label::new(None);
            popover_label.set_justify(gtk::Justification::Center);
            popover_label.set_halign(gtk::Align::Center);
            popover_content.append(&popover_image);
            popover_content.append(&popover_label);
            seek_popover.set_child(Some(&popover_content));

            let last_thumb_time: Rc<Cell<f64>> = Rc::new(Cell::new(-1.0));
            let thumb_pending: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            // Source ID of the pending popup delay timer (0 = no timer active)
            let popup_timer_id: Rc<Cell<Option<glib::SourceId>>> = Rc::new(Cell::new(None));

            let seek_motion = gtk::EventControllerMotion::new();

            seek_motion.connect_enter({
                let seek_popover = seek_popover.clone();
                let has_video = self.has_video.clone();
                let popup_timer_id = popup_timer_id.clone();
                move |_, _, _| {
                    if !has_video.get() {
                        return;
                    }
                    let delay = crate::settings::SETTINGS
                        .lock()
                        .map(|s| s.seek_preview_delay_ms)
                        .unwrap_or(300);
                    if delay == 0 {
                        seek_popover.popup();
                    } else {
                        let seek_popover = seek_popover.clone();
                        let popup_timer_id_weak = popup_timer_id.clone();
                        let id = glib::timeout_add_local_once(
                            std::time::Duration::from_millis(delay as u64),
                            move || {
                                // Clear our own ID — timer has fired, nothing to cancel
                                popup_timer_id_weak.set(None);
                                seek_popover.popup();
                            },
                        );
                        popup_timer_id.set(Some(id));
                    }
                }
            });

            seek_motion.connect_leave({
                let seek_popover = seek_popover.clone();
                let last_thumb_time = last_thumb_time.clone();
                let popup_timer_id = popup_timer_id.clone();
                move |_| {
                    // Cancel pending popup timer if still waiting
                    if let Some(id) = popup_timer_id.take() {
                        id.remove();
                    }
                    seek_popover.popdown();
                    last_thumb_time.set(-1.0);
                }
            });

            seek_motion.connect_motion({
                let scale = scale.clone();
                let seek_popover = seek_popover.clone();
                let popover_label = popover_label.clone();
                let popover_image = popover_image.clone();
                let has_video = self.has_video.clone();
                let player = self.player.clone();
                let current_video_path_thumb = self.current_video_path_thumb.clone();
                let last_thumb_time = last_thumb_time.clone();
                let thumb_pending = thumb_pending.clone();
                let last_duration = Rc::new(Cell::new(0.0f64));
                move |_, x, _| {
                    if !has_video.get() {
                        return;
                    }

                    let duration = if let Ok(p) = player.try_borrow() {
                        let d = p.get_duration();
                        last_duration.set(d);
                        d
                    } else {
                        last_duration.get()
                    };
                    if duration <= 0.0 {
                        return;
                    }

                    // Calculate hovered time from X position on trough
                    let range_rect = gtk::prelude::RangeExt::range_rect(&scale);
                    let trough_start = range_rect.x() + 1;
                    let trough_length = range_rect.width() - 2;
                    if trough_length <= 0 {
                        return;
                    }
                    let clamped_x = x.clamp(
                        trough_start as f64,
                        (trough_start + trough_length) as f64,
                    );
                    let progress = (clamped_x - trough_start as f64) / trough_length as f64;
                    let time = progress * duration;

                    // Position popover above cursor (offset down so cursor can't enter it)
                    let rect = gtk::gdk::Rectangle::new(
                        clamped_x as i32,
                        range_rect.y() - 22,
                        1,
                        1,
                    );
                    seek_popover.set_pointing_to(Some(&rect));

                    // Update time label
                    let show_hours = duration >= 3600.0;
                    popover_label.set_text(&format_time(time, show_hours));

                    // Generate thumbnail — throttled to 1s granularity
                    let time_int = time as i64;
                    if time_int != last_thumb_time.get() as i64 && !thumb_pending.get() {
                        last_thumb_time.set(time);
                        let video_path = current_video_path_thumb.borrow().clone();
                        if let Some(path) = video_path {
                            thumb_pending.set(true);
                            let popover_image = popover_image.clone();
                            let thumb_pending = thumb_pending.clone();
                            let thumb_path =
                                format!("/tmp/gsubtitler_thumb_{}.png", std::process::id());
                            let time_secs = time as i32;
                            glib::spawn_future_local(async move {
                                let thumb_path_clone = thumb_path.clone();
                                let result = gio::spawn_blocking(move || {
                                    let time_str = format!(
                                        "{:02}:{:02}:{:02}",
                                        time_secs / 3600,
                                        (time_secs % 3600) / 60,
                                        time_secs % 60
                                    );
                                    let ok = std::process::Command::new("ffmpegthumbnailer")
                                        .args([
                                            "-i",
                                            &path,
                                            "-o",
                                            &thumb_path_clone,
                                            "-t",
                                            &time_str,
                                            "-s",
                                            "256",
                                        ])
                                        .output()
                                        .map(|o| o.status.success())
                                        .unwrap_or(false);
                                    if ok {
                                        std::fs::read(&thumb_path_clone).ok()
                                    } else {
                                        None
                                    }
                                })
                                .await;
                                if let Ok(Some(bytes)) = result {
                                    if !bytes.is_empty() {
                                        let gbytes = glib::Bytes::from(&bytes);
                                        if let Ok(texture) =
                                            gtk::gdk::Texture::from_bytes(&gbytes)
                                        {
                                            popover_image.set_paintable(Some(&texture));
                                        }
                                    }
                                }
                                thumb_pending.set(false);
                            });
                        }
                    }
                }
            });

            scale.add_controller(seek_motion);
            self.position_scale.replace(Some(scale));
        }

        if let Some(btn) = builder.object::<gtk::Button>("play_pause_btn") {
            let player = self.player.clone();
            let has_video = self.has_video.clone();
            btn.connect_clicked(move |btn| {
                if !has_video.get() { return; }
                if let Ok(mut p) = player.try_borrow_mut() {
                    if p.is_paused() {
                        let _ = p.play();
                        btn.set_icon_name("gsubtitler-pause-symbolic");
                    } else {
                        let _ = p.pause();
                        btn.set_icon_name("gsubtitler-play-symbolic");
                    }
                }
            });
            self.play_pause_btn.replace(Some(btn));
        }

        if let Some(label) = builder.object::<gtk::Label>("current_time_label") {
            self.current_time_label.replace(Some(label));
        }
        if let Some(label) = builder.object::<gtk::Label>("duration_label") {
            self.duration_label.replace(Some(label));
        }

        // Seek buttons
        {
            let seek_configs: &[(&str, f64)] = &[
                ("seek_back_5s_btn", -5.0),
                ("seek_back_1s_btn", -1.0),
                ("seek_back_100ms_btn", -0.1),
                ("seek_fwd_100ms_btn", 0.1),
                ("seek_fwd_1s_btn", 1.0),
                ("seek_fwd_5s_btn", 5.0),
            ];
            let mut buttons = Vec::new();
            for &(id, offset) in seek_configs {
                if let Some(btn) = builder.object::<gtk::Button>(id) {
                    let player = self.player.clone();
                    let has_video = self.has_video.clone();
                    // The orange marker follows the playhead by itself (waveform tick:
                    // drag = position − start of the selected subtitle), so it must not
                    // be shifted here as well — that used to double-count the seek or,
                    // with no tracked selection, leave a stale offset that later became
                    // a wrong sync point target.
                    btn.connect_clicked(move |_| {
                        if !has_video.get() { return; }
                        if let Ok(mut p) = player.try_borrow_mut() {
                            let _ = p.seek_relative(offset);
                        }
                    });
                    buttons.push(btn);
                }
            }
            self.seek_buttons.replace(buttons);
        }

        // --- Subtitle track selector (programmatic popover, like mpvg) ---

        if let Some(btn) = builder.object::<gtk::MenuButton>("subtitle_track_button") {
            let popover = gtk::Popover::new();
            let track_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
            track_box.set_margin_top(6);
            track_box.set_margin_bottom(6);
            track_box.set_margin_start(12);
            track_box.set_margin_end(12);

            let placeholder = gtk::Label::new(Some("No subtitle tracks"));
            track_box.append(&placeholder);

            popover.set_child(Some(&track_box));
            btn.set_popover(Some(&popover));
            popover.set_position(gtk::PositionType::Top);
            popover.set_has_arrow(true);

            self.subtitle_track_box.replace(Some(track_box));
            self.subtitle_track_button.replace(Some(btn));
        }

        // --- Audio track selector ---

        if let Some(btn) = builder.object::<gtk::MenuButton>("audio_track_button") {
            let popover = gtk::Popover::new();
            let track_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
            track_box.set_margin_top(6);
            track_box.set_margin_bottom(6);
            track_box.set_margin_start(12);
            track_box.set_margin_end(12);

            let placeholder = gtk::Label::new(Some("No audio tracks"));
            track_box.append(&placeholder);

            popover.set_child(Some(&track_box));
            btn.set_popover(Some(&popover));
            popover.set_position(gtk::PositionType::Top);
            popover.set_has_arrow(true);

            self.audio_track_box.replace(Some(track_box));
            self.audio_track_button.replace(Some(btn));
        }

        // --- Subtitle panel ---

        if let Some(toolbar) = builder.object::<adw::ToolbarView>("subtitle_toolbar") {
            self.subtitle_toolbar.replace(Some(toolbar));
        }

        if let Some(label) = builder.object::<gtk::Label>("subtitle_title_label") {
            self.subtitle_title_label.replace(Some(label));
        }

        if let Some(frame) = builder.object::<gtk::Frame>("subtitle_frame") {
            self.subtitle_frame.replace(Some(frame));
        }

        if let Some(scrolled) = builder.object::<gtk::ScrolledWindow>("subtitle_scrolled") {
            // Floating jump button: upper half → "jump to end", lower half → "jump to start".
            // Hidden when the list fits without scrolling.
            if let (Some(revealer), Some(btn)) = (
                builder.object::<gtk::Revealer>("subtitle_jump_revealer"),
                builder.object::<gtk::Button>("subtitle_jump_btn"),
            ) {
                let adj = scrolled.vadjustment();
                // true = button points down (jump to end)
                let points_down = Rc::new(Cell::new(true));

                let update = {
                    let revealer = revealer.clone();
                    let btn = btn.clone();
                    let points_down = points_down.clone();
                    move |adj: &gtk::Adjustment| {
                        let max = adj.upper() - adj.page_size();
                        // A few px of slack so a "nearly fitting" list doesn't get a button
                        revealer.set_reveal_child(max > 8.0);
                        let down = adj.value() < max / 2.0;
                        if down != points_down.get() {
                            points_down.set(down);
                            if down {
                                btn.set_icon_name("go-down-symbolic");
                                btn.set_tooltip_text(Some("Jump to end"));
                            } else {
                                btn.set_icon_name("go-up-symbolic");
                                btn.set_tooltip_text(Some("Jump to start"));
                            }
                        }
                    }
                };
                adj.connect_value_changed(update.clone());
                adj.connect_changed(update);

                let animation: Rc<RefCell<Option<adw::TimedAnimation>>> = Rc::new(RefCell::new(None));
                let scrolled_weak = scrolled.downgrade();
                btn.connect_clicked(move |_| {
                    let Some(scrolled) = scrolled_weak.upgrade() else { return };
                    let adj = scrolled.vadjustment();
                    let target = if points_down.get() {
                        adj.upper() - adj.page_size()
                    } else {
                        adj.lower()
                    };
                    if let Some(old) = animation.borrow_mut().take() {
                        old.pause();
                    }
                    let adj_anim = adj.clone();
                    let anim = adw::TimedAnimation::new(
                        &scrolled,
                        adj.value(),
                        target,
                        300,
                        adw::CallbackAnimationTarget::new(move |v| adj_anim.set_value(v)),
                    );
                    anim.set_easing(adw::Easing::EaseOutCubic);
                    anim.play();
                    animation.replace(Some(anim));
                });
            }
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
            // Setup DnD on subtitle area — CSS classes go on Frame (border stays visible)
            let drop_target =
                gtk::DropTarget::new(gio::File::static_type(), gtk::gdk::DragAction::COPY);

            let frame_ref = self.subtitle_frame.borrow().clone();
            if let Some(ref frame) = frame_ref {
                let f = frame.clone();
                drop_target.connect_enter(move |_, _, _| {
                    f.add_css_class("drop-active");
                    gtk::gdk::DragAction::COPY
                });

                let f = frame.clone();
                drop_target.connect_leave(move |_| {
                    f.remove_css_class("drop-active");
                });

                let window_weak = obj.downgrade();
                let f = frame.clone();
                drop_target.connect_drop(move |_, value, _, _| {
                    f.remove_css_class("drop-active");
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
            }

            content_box.add_controller(drop_target);
            self.subtitle_content_box.replace(Some(content_box));
        }

        if let Some(empty_state) = builder.object::<gtk::Box>("subtitle_empty_state") {
            self.subtitle_empty_state.replace(Some(empty_state));
        }

        // --- Subtitle status bar ---

        if let Some(label) = builder.object::<gtk::Label>("subtitle_count_label") {
            self.subtitle_count_label.replace(Some(label));
        }

        if let Some(label) = builder.object::<gtk::Label>("subtitle_line_ending_label") {
            self.subtitle_line_ending_label.replace(Some(label));
        }

        if let Some(label) = builder.object::<gtk::Label>("subtitle_encoding_label") {
            self.subtitle_encoding_label.replace(Some(label));
        }

        // --- Sidebar widgets ---

        // Logs: akcija `win.toggle-logs` (dugme, hamburger meni, Ctrl+L) — otvara / zatvara panel
        if let Some(btn) = builder.object::<gtk::Button>("log_button") {
            let log_split = self.log_split_view.borrow().clone();
            let log_tv = self.log_text_view.borrow().clone();
            let logs_action = gio::SimpleAction::new("toggle-logs", None);
            logs_action.connect_activate(move |_, _| {
                if let Some(ref split) = log_split {
                    let showing = split.shows_sidebar();
                    split.set_show_sidebar(!showing);
                    // Refresh content when opening
                    if !showing {
                        if let Some(ref tv) = log_tv {
                            crate::log_window::refresh_log_view(tv);
                        }
                    }
                }
            });
            obj.add_action(&logs_action);
            btn.set_action_name(Some("win.toggle-logs"));
            self.log_button.replace(Some(btn));
        }

        // Rename Subtitle Files: akcija `win.rename-subtitles` (dugme, hamburger meni,
        // Ctrl+Shift+R) — otvara panel, drugi put ga zatvara
        if let Some(btn) = builder.object::<gtk::Button>("rename_button") {
            let rename_split = self.rename_split_view.borrow().clone();
            let obj_weak = obj.downgrade();
            let rename_action = gio::SimpleAction::new("rename-subtitles", None);
            rename_action.connect_activate(move |_, _| {
                let Some(ref split) = rename_split else { return };
                if split.shows_sidebar() {
                    split.set_show_sidebar(false);
                    return;
                }
                // Determine folder: video → subtitle → default
                if let Some(win) = obj_weak.upgrade() {
                    let imp = win.imp();
                    let folder = {
                        let video = imp.current_video_path_thumb.borrow().clone();
                        let subtitle = imp.subtitle_path.borrow().clone();
                        if let Some(ref vp) = video {
                            std::path::Path::new(vp).parent().map(|p| p.to_path_buf())
                        } else if let Some(ref sp) = subtitle {
                            sp.parent().map(|p| p.to_path_buf())
                        } else {
                            let default = crate::settings::SETTINGS
                                .lock().unwrap().rename_default_folder.clone();
                            if default.is_empty() { None } else { Some(std::path::PathBuf::from(default)) }
                        }
                    };
                    if let Some(ref panel_ref) = *imp.rename_panel.borrow() {
                        if let Some(path) = folder {
                            panel_ref.set_folder(&path);
                        } else {
                            panel_ref.rescan();
                        }
                    }
                }
                split.set_show_sidebar(true);
            });
            obj.add_action(&rename_action);
            btn.set_action_name(Some("win.rename-subtitles"));
            self.rename_button.replace(Some(btn));
        }

        if let Some(btn) = builder.object::<gtk::MenuButton>("menu_button") {
            self.menu_button.replace(Some(btn));
        }

        // --- Encoding combo row ---

        if let Some(row) = builder.object::<adw::ComboRow>("encoding_combo_row") {
            // Choices = Preferences › Languages › Subtitle Encodings
            crate::catalog_combo::setup(&row, crate::catalog_combo::CatalogKind::SubtitleEncoding);
            let window_weak = obj.downgrade();
            row.connect_notify_local(Some("selected"), move |row, _| {
                if crate::catalog_combo::is_reloading() {
                    return;
                }
                if let Some(window) = window_weak.upgrade() {
                    let imp = window.imp();
                    if imp.inhibit_encoding_change.get() {
                        return;
                    }
                    let Some(enc) = crate::catalog_combo::selected_id(row) else { return };
                    let path = imp.subtitle_path.borrow().clone();
                    if let Some(path) = path {
                        window.load_subtitle_forced(&path, Some(&enc));
                    }
                }
            });
            self.encoding_combo_row.replace(Some(row));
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

        // Any user input (click, key, scroll, drag) re-arms the waveform tick, which
        // stops itself while paused and idle (see wake_waveform / waveform tick).
        {
            let input = gtk::EventControllerLegacy::new();
            input.set_propagation_phase(gtk::PropagationPhase::Capture);
            let obj_weak = obj.downgrade();
            input.connect_event(move |_, event| {
                use gtk::gdk::EventType as E;
                let relevant = match event.event_type() {
                    E::ButtonPress | E::ButtonRelease | E::KeyPress | E::Scroll
                    | E::TouchBegin | E::TouchUpdate => true,
                    E::MotionNotify => event
                        .modifier_state()
                        .intersects(gtk::gdk::ModifierType::BUTTON1_MASK),
                    _ => false,
                };
                if relevant {
                    if let Some(w) = obj_weak.upgrade() {
                        w.wake_waveform();
                    }
                }
                glib::Propagation::Proceed
            });
            obj.add_controller(input);
        }

        if let Some(btn) = builder.object::<gtk::Button>("info_button") {
            let player = self.player.clone();
            btn.connect_clicked(move |_| {
                if let Ok(p) = player.try_borrow() {
                    p.toggle_stats();
                }
            });
            self.info_button.replace(Some(btn));
        }

        // Player shortcuts: each key "clicks" the existing button, so behaviour (and the
        // disabled state without a video) stays the same. Capture phase, so Space/arrows
        // work while the subtitle list or a button has focus — but keys are left alone
        // while typing (entries, the subtitle text view), inside dialogs (Preferences,
        // alerts) and, for arrows, in widgets that use them (other sliders, tab switchers).
        // The list in application.rs show_shortcuts() must follow these keys.
        {
            use gtk::gdk::{Key, ModifierType};
            let btn = |id: &str| builder.object::<gtk::Button>(id);
            let play = btn("play_pause_btn");
            let back_5s = btn("seek_back_5s_btn");
            let back_1s = btn("seek_back_1s_btn");
            let back_100ms = btn("seek_back_100ms_btn");
            let fwd_100ms = btn("seek_fwd_100ms_btn");
            let fwd_1s = btn("seek_fwd_1s_btn");
            let fwd_5s = btn("seek_fwd_5s_btn");
            let stats = btn("info_button");
            let sidebar = btn("toggle_sidebar_button");
            let audio_tracks = builder.object::<gtk::MenuButton>("audio_track_button");
            let subtitle_tracks = builder.object::<gtk::MenuButton>("subtitle_track_button");
            let position_scale = builder.object::<gtk::Scale>("position_scale");

            let keys = gtk::EventControllerKey::new();
            keys.set_propagation_phase(gtk::PropagationPhase::Capture);
            let obj_weak = obj.downgrade();
            keys.connect_key_pressed(move |_, key, _, state| {
                let Some(win) = obj_weak.upgrade() else { return glib::Propagation::Proceed };
                let mods = state & (ModifierType::CONTROL_MASK | ModifierType::SHIFT_MASK
                    | ModifierType::ALT_MASK | ModifierType::SUPER_MASK);

                if let Some(focus) = gtk::prelude::RootExt::focus(&win) {
                    let typing = focus.is::<gtk::Editable>()
                        || focus.is::<gtk::TextView>()
                        || focus.ancestor(adw::Dialog::static_type()).is_some();
                    if typing {
                        return glib::Propagation::Proceed;
                    }
                    let is_arrow = matches!(key, Key::Left | Key::Right);
                    let uses_arrows = (focus.is::<gtk::Range>()
                        && position_scale.as_ref().map_or(true, |s| focus != *s.upcast_ref::<gtk::Widget>()))
                        || focus.ancestor(adw::ToggleGroup::static_type()).is_some()
                        || focus.ancestor(adw::InlineViewSwitcher::static_type()).is_some();
                    if is_arrow && uses_arrows {
                        return glib::Propagation::Proceed;
                    }
                }

                let none = mods.is_empty();
                let shift = mods == ModifierType::SHIFT_MASK;
                let ctrl = mods == ModifierType::CONTROL_MASK;
                let target: Option<&gtk::Button> = match key {
                    Key::space if none => play.as_ref(),
                    Key::Left if none => back_1s.as_ref(),
                    Key::Right if none => fwd_1s.as_ref(),
                    Key::Left if shift => back_5s.as_ref(),
                    Key::Right if shift => fwd_5s.as_ref(),
                    Key::Left if ctrl => back_100ms.as_ref(),
                    Key::Right if ctrl => fwd_100ms.as_ref(),
                    Key::i | Key::I if shift => stats.as_ref(),
                    Key::F9 if none => sidebar.as_ref(),
                    Key::a | Key::A if none => {
                        if let Some(b) = audio_tracks.as_ref().filter(|b| b.is_sensitive()) {
                            b.popup();
                            return glib::Propagation::Stop;
                        }
                        None
                    }
                    Key::s | Key::S if none => {
                        if let Some(b) = subtitle_tracks.as_ref().filter(|b| b.is_sensitive()) {
                            b.popup();
                            return glib::Propagation::Stop;
                        }
                        None
                    }
                    _ => None,
                };
                match target {
                    Some(b) if b.is_sensitive() => {
                        b.emit_clicked();
                        glib::Propagation::Stop
                    }
                    // Known key but the button is disabled (no video): swallow Space and
                    // arrows anyway, so they don't move focus around the window instead
                    Some(_) => glib::Propagation::Stop,
                    None => glib::Propagation::Proceed,
                }
            });
            obj.add_controller(keys);
        }

        if let Some(btn) = builder.object::<gtk::MenuButton>("video_recent_btn") {
            let popover = build_recent_popover(true, obj.downgrade());
            btn.set_popover(Some(&popover));
            self.video_recent_btn.replace(Some(btn));
        }

        if let Some(btn) = builder.object::<gtk::MenuButton>("subtitle_recent_btn") {
            let popover = build_recent_popover(false, obj.downgrade());
            btn.set_popover(Some(&popover));
            self.subtitle_recent_btn.replace(Some(btn));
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
            let gl_area_weak = gl_area.downgrade();

            gl_area.connect_realize({
                let player = player.clone();
                let realize_called = realize_called.clone();
                let obj_weak = obj.downgrade();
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
                        app_log!("MPV init failed: {:?}", e);
                        return;
                    }

                    // New frame → wake the main loop (mpv render thread, see wakeup.rs)
                    p.get_mpv_wrapper_mut()
                        .set_update_callback(crate::mpv_engine::wakeup::notify_render);

                    // Create GL render context
                    if let Err(e) = p.create_render_context() {
                        app_log!("GL render context failed: {:?}", e);
                        return;
                    }

                    println!("MPV + GL initialized successfully");

                    // Video requested before mpv was ready (e.g. "Open With" at startup)
                    let obj_weak = obj_weak.clone();
                    glib::idle_add_local_once(move || {
                        if let Some(w) = obj_weak.upgrade() {
                            let pending = w.imp().pending_video_load.take();
                            if let Some(path) = pending {
                                w.start_mpv_load(path);
                            }
                        }
                    });
                }
            });

            // mpv → main loop wakeups (no polling timers, see mpv_engine/wakeup.rs).
            // `frame_pending` tells the render callback that mpv has a NEW frame
            // (vs. a redraw caused only by a size change).
            let frame_pending = Rc::new(Cell::new(false));
            {
                let has_video = self.has_video.clone();
                let frame_pending = frame_pending.clone();
                let player = self.player.clone();
                let obj_weak = obj.downgrade();
                crate::mpv_engine::wakeup::set_handler(move |wake| {
                    if wake.render && has_video.get() {
                        frame_pending.set(true);
                        if let Some(gl_area) = gl_area_weak.upgrade() {
                            gl_area.queue_render();
                        }
                    }
                    if wake.events {
                        if let Some(w) = obj_weak.upgrade() {
                            w.wake_waveform();
                        }
                        // Always drain (also without video) so mpv's queue never fills up
                        let events = match player.try_borrow() {
                            Ok(p) => p.drain_events(),
                            Err(_) => {
                                // Player busy (re-entrancy) — retry on the next loop pass
                                glib::idle_add_local_once(crate::mpv_engine::wakeup::notify_events);
                                return;
                            }
                        };
                        if events.file_loaded || events.video_info_changed {
                            if let Some(w) = obj_weak.upgrade() {
                                if events.file_loaded {
                                    w.on_mpv_file_loaded();
                                }
                                w.update_video_info_label();
                            }
                        }
                    }
                });
            }

            // --- GLArea render: mpv → offscreen frame cache → blit into GLArea ---
            // Dok se veličina menja (animacija sidebar-a, resize prozora), mpv NE
            // renderuje na svaku novu veličinu: renderuje samo nove video frame-ove na
            // poslednjoj smirenoj veličini, a GLArea skalira keš. Kad veličina miruje
            // RESIZE_SETTLE, jedan mpv render na novoj veličini. Vidi frame_cache.rs.
            const RESIZE_SETTLE: std::time::Duration = std::time::Duration::from_millis(120);
            let frame_cache = Rc::new(RefCell::new(
                crate::mpv_engine::frame_cache::FrameCache::default(),
            ));
            let last_fb_size = Rc::new(Cell::new((0i32, 0i32)));
            let last_resize_at: Rc<Cell<Option<std::time::Instant>>> = Rc::new(Cell::new(None));
            let was_resizing = Rc::new(Cell::new(false));
            let settle_scheduled = Rc::new(Cell::new(false));

            let player_render = self.player.clone();
            let has_video_render = self.has_video.clone();
            gl_area.connect_render(move |widget, _context| {
                let width = widget.width();
                let height = widget.height();

                if width <= 0 || height <= 0 {
                    return glib::Propagation::Stop;
                }

                let mut dst_fbo: i32 = 0;
                unsafe { gl::GetIntegerv(gl::FRAMEBUFFER_BINDING, &mut dst_fbo) };

                // Clear to black when no video
                if !has_video_render.get() {
                    frame_cache.borrow_mut().valid = false;
                    unsafe {
                        gl::ClearColor(0.0, 0.0, 0.0, 1.0);
                        gl::Clear(gl::COLOR_BUFFER_BIT);
                    }
                    return glib::Propagation::Stop;
                }

                let scale = widget.scale_factor();
                let fb = (width * scale, height * scale);

                // Track size changes; after the size stops changing, re-render sharp.
                let now = std::time::Instant::now();
                if fb != last_fb_size.get() {
                    last_fb_size.set(fb);
                    last_resize_at.set(Some(now));
                    if !settle_scheduled.get() {
                        settle_scheduled.set(true);
                        let gl_weak = widget.downgrade();
                        let last_resize_at = last_resize_at.clone();
                        let settle_scheduled = settle_scheduled.clone();
                        glib::timeout_add_local(std::time::Duration::from_millis(30), move || {
                            let settled = last_resize_at
                                .get()
                                .map_or(true, |t| t.elapsed() >= RESIZE_SETTLE);
                            if !settled {
                                return glib::ControlFlow::Continue;
                            }
                            settle_scheduled.set(false);
                            if let Some(gl) = gl_weak.upgrade() {
                                gl.queue_render();
                            }
                            glib::ControlFlow::Break
                        });
                    }
                }
                let resizing = last_resize_at
                    .get()
                    .map_or(false, |t| now.duration_since(t) < RESIZE_SETTLE);

                let Ok(mut p) = player_render.try_borrow_mut() else {
                    frame_cache.borrow().blit_to(dst_fbo as u32, fb.0, fb.1);
                    return glib::Propagation::Stop;
                };
                if !p.has_render_context() {
                    frame_cache.borrow().blit_to(dst_fbo as u32, fb.0, fb.1);
                    return glib::Propagation::Stop;
                }

                let mut cache = frame_cache.borrow_mut();
                // Start of a resize: remember the video's display aspect so the
                // scaled cache is laid out exactly like mpv would lay it out.
                if resizing && !was_resizing.get() {
                    cache.video_aspect = p.video_aspect();
                }
                was_resizing.set(resizing);

                let target = if cache.valid && resizing {
                    (cache.width, cache.height)
                } else {
                    fb
                };
                let new_frame = frame_pending.replace(false);
                let force = p.take_force_render();
                let need_mpv = !cache.valid
                    || new_frame
                    || force
                    || target != (cache.width, cache.height);

                if need_mpv {
                    cache.ensure_size(target.0, target.1);
                    p.render_to_fbo(cache.fbo(), target.0, target.1);
                    cache.valid = true;
                }
                drop(p);

                cache.blit_to(dst_fbo as u32, fb.0, fb.1);

                glib::Propagation::Stop
            });

            // --- GLArea resize: queue re-render at new size ---
            // Render callback decides: scaled cache while resizing, sharp mpv render once settled.
            let gl_area_resize = gl_area.clone();
            gl_area.connect_resize(move |_, _, _| {
                gl_area_resize.queue_render();
            });

            // Draggable video area (Celluloid-style)
            let video_drag = gtk::GestureDrag::new();
            video_drag.set_button(1);
            {
                let obj_weak = obj.downgrade();
                video_drag.connect_drag_update(move |gesture, offset_x, offset_y| {
                    if !crate::settings::SETTINGS
                        .lock()
                        .map(|s| s.video_area_draggable)
                        .unwrap_or(false)
                    {
                        return;
                    }
                    if offset_x * offset_x + offset_y * offset_y > 6.0 * 6.0 {
                        if let Some((start_x, start_y)) = gesture.start_point() {
                            if let Some(window) = obj_weak.upgrade() {
                                if let Some(surface) = window.surface() {
                                    if let Some(device) = gesture.device() {
                                        if let Ok(toplevel) =
                                            surface.downcast::<gtk::gdk::Toplevel>()
                                        {
                                            toplevel.begin_move(
                                                &device,
                                                1,
                                                start_x,
                                                start_y,
                                                gtk::gdk::CURRENT_TIME,
                                            );
                                            gesture.set_state(
                                                gtk::EventSequenceState::Claimed,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                });
            }
            gl_area.add_controller(video_drag);

            // --- Scroll wheel on GLArea → volume control ---
            let player_vol = self.player.clone();
            let has_video_vol = self.has_video.clone();
            let current_volume = self.current_volume.clone();
            let osd_version = self.volume_osd_version.clone();
            let window_weak_vol = obj.downgrade();
            let scroll_ctrl = gtk::EventControllerScroll::new(
                gtk::EventControllerScrollFlags::VERTICAL,
            );
            scroll_ctrl.connect_scroll(move |_, _dx, dy| {
                if !has_video_vol.get() {
                    return glib::Propagation::Proceed;
                }
                let delta = if dy < 0.0 { 5.0_f64 } else { -5.0_f64 };
                let new_vol = (current_volume.get() + delta).clamp(0.0, 100.0);
                current_volume.set(new_vol);
                if let Ok(p) = player_vol.try_borrow() {
                    p.set_volume(new_vol);
                }
                // Show OSD — look up label via window to avoid stale clone
                if let Some(window) = window_weak_vol.upgrade() {
                    if let Some(ref label) = *window.imp().volume_osd_label.borrow() {
                        label.set_text(&format!("Volume: {}%", new_vol as u32));
                        label.set_visible(true);
                        let ver = osd_version.get().wrapping_add(1);
                        osd_version.set(ver);
                        let label_weak = label.downgrade();
                        let osd_version2 = osd_version.clone();
                        glib::timeout_add_local_once(
                            std::time::Duration::from_millis(1500),
                            move || {
                                if osd_version2.get() == ver {
                                    if let Some(l) = label_weak.upgrade() {
                                        l.set_visible(false);
                                    }
                                }
                            },
                        );
                    }
                }
                glib::Propagation::Stop
            });
            gl_area.add_controller(scroll_ctrl);

            self.gl_area.replace(Some(gl_area));
        }

        // --- Volume OSD overlay ---
        if let Some(overlay) = builder.object::<gtk::Overlay>("video_overlay") {
            let osd = gtk::Label::new(Some("100%"));
            osd.set_halign(gtk::Align::End);
            osd.set_valign(gtk::Align::Start);
            osd.set_margin_top(32);
            osd.set_margin_end(32);
            osd.add_css_class("volume-osd");
            osd.set_visible(false);
            osd.set_can_target(false); // don't capture mouse events

            overlay.add_overlay(&osd);
            self.volume_osd_label.replace(Some(osd));
            self.video_overlay.replace(Some(overlay));
        }

        // --- Zoom scale (sidebar) ---
        // Maps scale position 0–7 to predefined window sizes.
        const ZOOM_LEVELS_MS: [f64; 8] = [
            5_000.0,     // 5s
            10_000.0,    // 10s
            20_000.0,    // 20s
            60_000.0,    // 1m
            300_000.0,   // 5m
            900_000.0,   // 15m
            1_800_000.0, // 30m
            3_600_000.0, // 1h
        ];
        if let Some(scale) = builder.object::<gtk::Scale>("waveform_zoom_scale") {
            let zoom_cell = Rc::clone(&self.waveform_zoom_ms);
            scale.connect_value_changed(move |s| {
                let idx = s.value().round() as usize;
                let ms = ZOOM_LEVELS_MS[idx.min(7)];
                zoom_cell.set(ms);
            });
        }

        // --- Sync mode radio buttons ---
        {
            let sync_mode = Rc::clone(&self.sync_mode);

            let simple = builder.object::<gtk::CheckButton>("sync_mode_simple_radio");
            let waveform = builder.object::<gtk::CheckButton>("sync_mode_waveform_radio");
            let vad = builder.object::<gtk::CheckButton>("sync_mode_vad_radio");

            if let Some(ref btn) = simple {
                let sm = Rc::clone(&sync_mode);
                let win = obj.downgrade();
                btn.connect_toggled(move |b| {
                    if b.is_active() {
                        sm.set(0);
                        if let Some(w) = win.upgrade() {
                            if let Some(da) = w.imp().waveform_drawing_area.borrow().as_ref() {
                                da.queue_draw();
                            }
                        }
                    }
                });
            }
            if let Some(ref btn) = waveform {
                let sm = Rc::clone(&sync_mode);
                let win = obj.downgrade();
                btn.connect_toggled(move |b| {
                    if b.is_active() {
                        sm.set(1);
                        if let Some(w) = win.upgrade() {
                            if let Some(da) = w.imp().waveform_drawing_area.borrow().as_ref() {
                                da.queue_draw();
                            }
                        }
                    }
                });
            }
            if let Some(ref btn) = vad {
                let sm = Rc::clone(&sync_mode);
                let win = obj.downgrade();
                btn.connect_toggled(move |b| {
                    if b.is_active() {
                        sm.set(2);
                        if let Some(w) = win.upgrade() {
                            if let Some(da) = w.imp().waveform_drawing_area.borrow().as_ref() {
                                da.queue_draw();
                            }
                        }
                    }
                });
            }

            self.sync_mode_simple_radio.replace(simple);
            self.sync_mode_waveform_radio.replace(waveform);
            self.sync_mode_vad_radio.replace(vad);
        }

        // --- Auto sync buttons ---
        {
            if let Some(list) = builder.object::<gtk::ListBox>("auto_sync_list") {
                self.auto_sync_list.replace(Some(list));
            }
            if let Some(row) = builder.object::<adw::ActionRow>("auto_sync_offset_row") {
                self.auto_sync_offset_row.replace(Some(row));
            }
            if let Some(radio) = builder.object::<gtk::CheckButton>("auto_sync_offset_radio") {
                self.auto_sync_offset_radio.replace(Some(radio));
            }
            if let Some(lbl) = builder.object::<gtk::Label>("auto_sync_offset_value") {
                self.auto_sync_offset_value.replace(Some(lbl));
            }
            if let Some(row) = builder.object::<adw::ActionRow>("auto_sync_fps_row") {
                self.auto_sync_fps_row.replace(Some(row));
            }
            if let Some(radio) = builder.object::<gtk::CheckButton>("auto_sync_fps_radio") {
                self.auto_sync_fps_radio.replace(Some(radio));
            }
            if let Some(lbl) = builder.object::<gtk::Label>("auto_sync_fps_value") {
                self.auto_sync_fps_value.replace(Some(lbl));
            }
            if let Some(row) = builder.object::<adw::ActionRow>("auto_sync_piecewise_row") {
                self.auto_sync_piecewise_row.replace(Some(row));
            }
            if let Some(radio) = builder.object::<gtk::CheckButton>("auto_sync_piecewise_radio") {
                self.auto_sync_piecewise_radio.replace(Some(radio));
            }
            if let Some(lbl) = builder.object::<gtk::Label>("auto_sync_piecewise_value") {
                self.auto_sync_piecewise_value.replace(Some(lbl));
            }
            // When the user switches the auto-sync radio, Apply follows whether
            // the selected option has a result.
            {
                let radios = [
                    self.auto_sync_offset_radio.borrow().clone(),
                    self.auto_sync_fps_radio.borrow().clone(),
                    self.auto_sync_piecewise_radio.borrow().clone(),
                ];
                for radio in radios.into_iter().flatten() {
                    let win = obj.downgrade();
                    radio.connect_toggled(move |r| {
                        if !r.is_active() {
                            return;
                        }
                        if let Some(w) = win.upgrade() {
                            w.update_auto_sync_apply_sensitivity();
                        }
                    });
                }
            }

            if let Some(btn) = builder.object::<gtk::Button>("auto_sync_find_btn") {
                let win = obj.downgrade();
                btn.connect_clicked(move |_| {
                    if let Some(w) = win.upgrade() {
                        w.auto_find_offset();
                    }
                });
                self.auto_sync_find_btn.replace(Some(btn));
            }
            if let Some(btn) = builder.object::<gtk::Button>("auto_sync_apply_btn") {
                let win = obj.downgrade();
                btn.connect_clicked(move |_| {
                    if let Some(w) = win.upgrade() {
                        w.apply_auto_offset();
                    }
                });
                self.auto_sync_apply_btn.replace(Some(btn));
            }
        }

        // --- Waveform drawing area ---
        if let Some(da) = builder.object::<gtk::DrawingArea>("waveform_drawing_area") {
            let data_arc = self.waveform_data.clone();
            let vad_arc = self.vad_segments.clone();
            let scroll_cell = Rc::clone(&self.waveform_scroll_ms);
            let zoom_cell = Rc::clone(&self.waveform_zoom_ms);
            let subs_cell = Rc::clone(&self.waveform_subtitles);
            let selected_cell = Rc::clone(&self.waveform_selected_idx);
            let drag_ms_cell = Rc::clone(&self.waveform_sub_drag_ms);
            let sync_mode_cell = Rc::clone(&self.sync_mode);

            // Tick callback: every frame while active — scroll follows the player
            // position, waveform redraws. Active only while needed: it stops itself
            // when there's no video, or the video is paused and nothing changed for
            // ~0.5 s (WAVEFORM_IDLE_TICKS). `wake_waveform()` re-arms it on any mpv
            // event (play/pause, seek, file loaded) and any user input in the window,
            // so state changes made elsewhere (selection, zoom, drag, sync mode…)
            // still get drawn. Previously it ran at display rate forever.
            {
                const WAVEFORM_IDLE_TICKS: u32 = 30;
                let player = self.player.clone();
                let scroll_cell = Rc::clone(&self.waveform_scroll_ms);
                let zoom_cell = Rc::clone(&self.waveform_zoom_ms);
                let has_video = self.has_video.clone();
                let drag_ms_tick = Rc::clone(&self.waveform_sub_drag_ms);
                let dragging_tick = Rc::clone(&self.waveform_dragging);
                let selected_tick = Rc::clone(&self.waveform_selected_idx);
                let subs_tick = Rc::clone(&self.waveform_subtitles);
                let active = Rc::new(Cell::new(false));
                let idle_ticks = Rc::new(Cell::new(0u32));
                let da_weak = da.downgrade();
                let start: Rc<dyn Fn()> = Rc::new(move || {
                    idle_ticks.set(0);
                    if active.replace(true) {
                        return;
                    }
                    let Some(da) = da_weak.upgrade() else { return };
                    let player = player.clone();
                    let scroll_cell = scroll_cell.clone();
                    let zoom_cell = zoom_cell.clone();
                    let has_video = has_video.clone();
                    let drag_ms_tick = drag_ms_tick.clone();
                    let dragging_tick = dragging_tick.clone();
                    let selected_tick = selected_tick.clone();
                    let subs_tick = subs_tick.clone();
                    let active = active.clone();
                    let idle_ticks = idle_ticks.clone();
                    let last_pos = Cell::new(f64::NAN);
                    da.add_tick_callback(move |da, _clock| {
                        if !has_video.get() {
                            da.queue_draw();
                            active.set(false);
                            return glib::ControlFlow::Break;
                        }
                        let Ok(p) = player.try_borrow() else {
                            return glib::ControlFlow::Continue;
                        };
                        let pos_ms = p.get_time_pos() * 1000.0;
                        let paused = p.is_paused();
                        drop(p);

                        let window_ms = zoom_cell.get();
                        scroll_cell.set(pos_ms - window_ms / 2.0);

                        // Keep orange box synced with playhead when not actively dragging
                        if !dragging_tick.get() {
                            let idx = selected_tick.get();
                            if idx >= 0 {
                                let subs = subs_tick.borrow();
                                if let Some(&(sub_start, _)) = subs.get(idx as usize) {
                                    drag_ms_tick.set(pos_ms - sub_start as f64);
                                }
                            }
                        }

                        da.queue_draw();

                        let moved = last_pos.replace(pos_ms) != pos_ms;
                        if !paused || moved || dragging_tick.get() {
                            idle_ticks.set(0);
                        } else {
                            idle_ticks.set(idle_ticks.get() + 1);
                            if idle_ticks.get() >= WAVEFORM_IDLE_TICKS {
                                active.set(false);
                                return glib::ControlFlow::Break;
                            }
                        }
                        glib::ControlFlow::Continue
                    });
                });
                self.waveform_tick_start.replace(Some(WaveformTickStart(start)));
            }

            // Drag gesture to reposition selected subtitle marker
            {
                let scroll_cell = Rc::clone(&self.waveform_scroll_ms);
                let zoom_cell = Rc::clone(&self.waveform_zoom_ms);
                let subs_cell = Rc::clone(&self.waveform_subtitles);
                let selected_cell = Rc::clone(&self.waveform_selected_idx);
                let drag_ms = Rc::clone(&self.waveform_sub_drag_ms);
                let drag_start = Rc::clone(&self.waveform_drag_start_offset);
                let dragging = Rc::clone(&self.waveform_dragging);

                let gesture = gtk::GestureDrag::new();
                gesture.set_button(gtk::gdk::BUTTON_PRIMARY);

                let scroll_c = Rc::clone(&scroll_cell);
                let zoom_c = Rc::clone(&zoom_cell);
                let subs_c = Rc::clone(&subs_cell);
                let selected_c = Rc::clone(&selected_cell);
                let drag_ms_c = Rc::clone(&drag_ms);
                let drag_start_c = Rc::clone(&drag_start);
                let dragging_begin = Rc::clone(&dragging);
                gesture.connect_drag_begin(move |gesture, start_x, _start_y| {
                    let idx = selected_c.get();
                    if idx < 0 {
                        gesture.set_state(gtk::EventSequenceState::Denied);
                        return;
                    }
                    let subs = subs_c.borrow();
                    let Some(&(sub_start, sub_end)) = subs.get(idx as usize) else {
                        gesture.set_state(gtk::EventSequenceState::Denied);
                        return;
                    };
                    let scroll = scroll_c.get();
                    let window_ms = zoom_c.get();
                    let Some(widget) = gesture.widget() else { return; };
                    let width = widget.width() as f64;
                    let drag_offset = drag_ms_c.get();
                    let x0 = ((sub_start as f64 + drag_offset - scroll) / window_ms * width) - 8.0;
                    let x1 = ((sub_end as f64 + drag_offset - scroll) / window_ms * width) + 8.0;
                    if start_x < x0 || start_x > x1 {
                        gesture.set_state(gtk::EventSequenceState::Denied);
                        return;
                    }
                    drag_start_c.set(drag_ms_c.get());
                    dragging_begin.set(true);
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                });

                let zoom_c2 = Rc::clone(&zoom_cell);
                let drag_ms_c2 = Rc::clone(&drag_ms);
                let drag_start_c2 = Rc::clone(&drag_start);
                let subs_c2 = Rc::clone(&subs_cell);
                let selected_c2 = Rc::clone(&selected_cell);
                let player_c2 = self.player.clone();
                gesture.connect_drag_update(move |gesture, dx, _dy| {
                    let Some(widget) = gesture.widget() else { return; };
                    let width = widget.width() as f64;
                    if width <= 0.0 { return; }
                    let ms_per_px = zoom_c2.get() / width;
                    let new_offset = drag_start_c2.get() + dx * ms_per_px;
                    drag_ms_c2.set(new_offset);

                    // Seek video to subtitle start + drag offset
                    let idx = selected_c2.get();
                    if idx >= 0 {
                        let subs = subs_c2.borrow();
                        if let Some(&(sub_start, _)) = subs.get(idx as usize) {
                            let seek_ms = (sub_start as f64 + new_offset).max(0.0);
                            let _ = player_c2.borrow_mut().seek_absolute(seek_ms / 1000.0);
                        }
                    }
                });

                let dragging_end = Rc::clone(&dragging);
                gesture.connect_drag_end(move |_gesture, _dx, _dy| {
                    dragging_end.set(false);
                });

                da.add_controller(gesture);
            }

            da.set_draw_func(move |_da, cr, width, height| {
                let mode = sync_mode_cell.get();
                // Mode 0 (Simple Sync): no waveform rendering
                if mode == 0 { return; }
                let guard = data_arc.lock().unwrap();
                let Some(ref data) = *guard else { return };
                let vad_guard = vad_arc.lock().unwrap();
                let vad: &[crate::waveform::VadSegment] = if mode == 2 {
                    vad_guard.as_deref().unwrap_or(&[])
                } else {
                    &[]
                };

                let window_ms = zoom_cell.get();
                let scroll = scroll_cell.get();
                let w = width as f64;
                let h = height as f64;

                // Zone layout (pixels):
                //   Mode 1: [0..amp_h] amplitude (75%), [amp_h..h] subtitles (25%)
                //   Mode 2: [0..amp_h] amplitude (70%), [amp_h..sub_y] VAD (15%), [sub_y..h] subtitles (15%)
                let (amp_h, sub_y, sub_h) = if mode == 2 {
                    let a = (h * 0.70).floor();
                    let v = (h * 0.15).floor();
                    (a, a + v, h - a - v)
                } else {
                    let a = (h * 0.75).floor();
                    (a, a, h - a)
                };

                // Thin separator lines between zones
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.08);
                cr.set_line_width(1.0);
                cr.move_to(0.0, amp_h + 0.5);
                cr.line_to(w, amp_h + 0.5);
                let _ = cr.stroke();
                if mode == 2 {
                    cr.move_to(0.0, sub_y + 0.5);
                    cr.line_to(w, sub_y + 0.5);
                    let _ = cr.stroke();
                }

                let start_ms = scroll;
                let end_ms = scroll + window_ms;
                let peaks = data.peaks_for_range(start_ms, end_ms, width as usize);

                // --- Zone 1: Amplitude (top 60%) ---
                let amp_mid = amp_h / 2.0;
                let scale = amp_mid * 0.92 / data.max_peak as f64;
                cr.set_source_rgb(0.35, 0.35, 0.45);
                for (x, (lo, hi)) in peaks.iter().enumerate() {
                    let y_top = (amp_mid - *hi as f64 * scale).max(0.0);
                    let y_bot = (amp_mid - *lo as f64 * scale).min(amp_h);
                    cr.rectangle(x as f64, y_top, 1.0, (y_bot - y_top).max(1.0));
                }
                let _ = cr.fill();

                // --- Zone 2: VAD segments (middle 20%) ---
                // Three shades of blue by confidence:
                //   > 0.80 → dark blue  (high confidence)
                //   > 0.55 → mid blue   (moderate)
                //   else   → light blue (low)
                for seg in vad.iter() {
                    if (seg.end_ms as f64) < start_ms || (seg.start_ms as f64) > end_ms {
                        continue;
                    }
                    let x0 = ((seg.start_ms as f64 - scroll) / window_ms * w).max(-1.0);
                    let x1 = ((seg.end_ms   as f64 - scroll) / window_ms * w).min(w + 1.0);
                    let rect_w = (x1 - x0).max(2.0);
                    if seg.confidence > 0.80 {
                        cr.set_source_rgba(0.08, 0.25, 0.82, 0.90); // dark blue
                    } else if seg.confidence > 0.55 {
                        cr.set_source_rgba(0.18, 0.45, 0.90, 0.80); // mid blue
                    } else {
                        cr.set_source_rgba(0.35, 0.65, 1.00, 0.65); // light blue
                    }
                    cr.rectangle(x0, amp_h, rect_w, sub_y - amp_h);
                    let _ = cr.fill();
                }

                // --- Zone 3: Subtitle blocks (bottom 20%) ---
                {
                    let subs = subs_cell.borrow();
                    let selected = selected_cell.get();
                    let playhead_ms = scroll + window_ms / 2.0;

                    for (i, &(sub_start, sub_end)) in subs.iter().enumerate() {
                        let is_selected = selected == i as i32;
                        let effective_start = if is_selected {
                            sub_start as f64 + drag_ms_cell.get()
                        } else {
                            sub_start as f64
                        };
                        let effective_end = if is_selected {
                            sub_end as f64 + drag_ms_cell.get()
                        } else {
                            sub_end as f64
                        };
                        let x0 = ((effective_start - scroll) / window_ms * w).max(-1.0);
                        let x1 = ((effective_end - scroll) / window_ms * w).min(w + 1.0);
                        if x1 < 0.0 || x0 > w {
                            continue;
                        }
                        let rect_w = (x1 - x0).max(2.0);

                        let is_active = playhead_ms >= sub_start as f64
                            && playhead_ms <= sub_end as f64;

                        if is_selected {
                            cr.set_source_rgba(1.0, 0.60, 0.10, 0.85); // amber
                        } else if is_active {
                            cr.set_source_rgba(0.35, 0.80, 0.35, 0.85); // bright green (playing)
                        } else if !vad.is_empty() {
                            // Color by alignment with nearest VAD segment start.
                            // offset = sub_start - nearest_vad_start  (negative = subtitle is early)
                            let nearest = vad
                                .iter()
                                .filter(|s| s.confidence > 0.55)
                                .min_by_key(|s| {
                                    (s.start_ms as i64 - sub_start as i64).unsigned_abs()
                                });
                            match nearest {
                                None => cr.set_source_rgba(0.35, 0.60, 1.0, 0.60),
                                Some(seg) => {
                                    let offset =
                                        sub_start as i64 - seg.start_ms as i64;
                                    match offset {
                                        -200..=150 =>
                                            cr.set_source_rgba(0.25, 0.78, 0.32, 0.85), // green
                                        -300..=-201 | 151..=400 =>
                                            cr.set_source_rgba(0.92, 0.78, 0.18, 0.85), // yellow
                                        _ =>
                                            cr.set_source_rgba(0.88, 0.28, 0.22, 0.85), // red
                                    }
                                }
                            }
                        } else {
                            cr.set_source_rgba(0.35, 0.60, 1.0, 0.60); // blue (no VAD yet)
                        }
                        cr.rectangle(x0, sub_y, rect_w, sub_h);
                        let _ = cr.fill();

                        // Show subtitle index if block is wide enough
                        if rect_w > 20.0 {
                            cr.set_source_rgba(1.0, 1.0, 1.0, 0.85);
                            cr.select_font_face(
                                "Sans",
                                gtk::cairo::FontSlant::Normal,
                                gtk::cairo::FontWeight::Normal,
                            );
                            cr.set_font_size(9.0);
                            let _ = cr.move_to(
                                (x0 + 3.0).min(w - 4.0),
                                sub_y + sub_h * 0.72,
                            );
                            let _ = cr.show_text(&format!("{}", i + 1));
                        }
                    }

                    // Drag offset label
                    let drag_offset = drag_ms_cell.get();
                    if drag_offset.abs() > 1.0 {
                        if let Some(&(sub_start, _)) =
                            subs.get(selected as usize).filter(|_| selected >= 0)
                        {
                            let marker_x =
                                ((sub_start as f64 + drag_offset - scroll) / window_ms * w)
                                    .clamp(0.0, w);

                            let sign = if drag_offset >= 0.0 { "+" } else { "-" };
                            let abs = drag_offset.abs();
                            let label = if abs < 1000.0 {
                                format!("{}{:.0}ms", sign, abs)
                            } else if abs < 60_000.0 {
                                format!("{}{:.1}s", sign, abs / 1000.0)
                            } else {
                                let m = (abs / 60_000.0).floor() as u32;
                                let s = (abs % 60_000.0) / 1000.0;
                                format!("{}{}m{:.0}s", sign, m, s)
                            };

                            cr.select_font_face("Sans",
                                gtk::cairo::FontSlant::Normal,
                                gtk::cairo::FontWeight::Normal);
                            cr.set_font_size(12.0);

                            let Ok(extents) = cr.text_extents(&label) else { return };
                            let text_w = extents.width();
                            let text_h = extents.height();
                            let text_y = text_h + 8.0; // near top with offset

                            // + → desno od markera, - → levo
                            let text_x = if drag_offset >= 0.0 {
                                (marker_x + 6.0).min(w - text_w - 2.0)
                            } else {
                                (marker_x - text_w - 6.0).max(2.0)
                            };

                            // Accent color from libadwaita StyleManager
                            let accent_rgba = adw::StyleManager::default().accent_color().to_rgba();
                            let (ar, ag, ab) = (accent_rgba.red() as f64, accent_rgba.green() as f64, accent_rgba.blue() as f64);
                            cr.set_source_rgba(ar, ag, ab, 1.0);
                            let _ = cr.move_to(text_x, text_y);
                            let _ = cr.show_text(&label);
                        }
                    }
                }

                // --- Playhead — spans all zones ---
                {
                    let x = (w / 2.0).floor() + 0.5;
                    let tri_w = 8.0;
                    let tri_h = 12.0;

                    cr.set_source_rgb(1.0, 0.55, 0.0); // orange

                    // Downward triangle at top
                    cr.move_to(x - tri_w, 0.0);
                    cr.line_to(x + tri_w, 0.0);
                    cr.line_to(x, tri_h);
                    cr.close_path();
                    let _ = cr.fill();

                    // Vertical line through all zones
                    cr.set_line_width(1.5);
                    cr.move_to(x, tri_h);
                    cr.line_to(x, h);
                    let _ = cr.stroke();
                }
            });

            self.waveform_drawing_area.replace(Some(da));
        }

        if let Some(spinner) = builder.object::<adw::Spinner>("waveform_spinner") {
            self.waveform_spinner.replace(Some(spinner));
        }
        if let Some(icon) = builder.object::<gtk::Image>("waveform_done_icon") {
            self.waveform_done_icon.replace(Some(icon));
        }
        if let Some(spinner) = builder.object::<adw::Spinner>("waveform_area_spinner") {
            self.waveform_area_spinner.replace(Some(spinner));
        }
        if let Some(btn) = builder.object::<gtk::Button>("waveform_analyze_btn") {
            let window_weak = obj.downgrade();
            btn.connect_clicked(move |_| {
                if let Some(window) = window_weak.upgrade() {
                    let imp = window.imp();
                    let video_path = imp.current_video_path_thumb.borrow().clone();
                    if let Some(path_str) = video_path {
                        // Auto-switch to Sync+VAD Silero mode when analysis starts
                        if imp.sync_mode.get() == 0 {
                            imp.sync_mode.set(2);
                            if let Some(ref radio) = *imp.sync_mode_vad_radio.borrow() {
                                radio.set_active(true);
                            }
                        }
                        window.start_waveform_extraction(std::path::PathBuf::from(path_str));
                    }
                }
            });
            self.waveform_analyze_btn.replace(Some(btn));
        }

        // --- 250ms UI update timer (position, time labels, play/pause icon, track list) ---
        {
            let player = self.player.clone();
            let has_video = self.has_video.clone();
            let position_scale = self.position_scale.borrow().clone();
            let current_time_label = self.current_time_label.borrow().clone();
            let duration_label = self.duration_label.borrow().clone();
            let play_pause_btn = self.play_pause_btn.borrow().clone();
            let seek_buttons = self.seek_buttons.borrow().clone();
            let controls_enabled = self.playback_controls_enabled.clone();
            let window_weak = obj.downgrade();
            let waveform_data = self.waveform_data.clone();
            let waveform_loading = self.waveform_loading.clone();
            let waveform_spinner = self.waveform_spinner.borrow().clone();
            let waveform_done_icon = self.waveform_done_icon.borrow().clone();
            let waveform_area_spinner = self.waveform_area_spinner.borrow().clone();
            let waveform_analyze_btn = self.waveform_analyze_btn.borrow().clone();
            let waveform_indicator_state = Rc::new(Cell::new(255u8)); // 255=uninit, 0=idle, 1=loading, 2=done
            let vad_analysis_done = Rc::clone(&self.vad_analysis_done);
            let auto_sync_list = self.auto_sync_list.borrow().clone();

            glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
                if !has_video.get() {
                    return glib::ControlFlow::Continue;
                }

                // Enable controls once video is loaded
                if !controls_enabled.get() {
                    controls_enabled.set(true);
                    if let Some(ref scale) = position_scale {
                        scale.set_sensitive(true);
                    }
                    if let Some(ref btn) = play_pause_btn {
                        btn.set_sensitive(true);
                    }
                    for btn in &seek_buttons {
                        btn.set_sensitive(true);
                    }
                }

                // Refresh track dropdowns
                if let Some(window) = window_weak.upgrade() {
                    window.refresh_subtitle_tracks();
                    window.refresh_audio_tracks();
                }

                // Read playback state (scoped borrow)
                let (current_time, duration, is_paused) = {
                    if let Ok(p) = player.try_borrow() {
                        (p.get_time_pos(), p.get_duration(), p.is_paused())
                    } else {
                        return glib::ControlFlow::Continue;
                    }
                };

                if duration > 0.0 {
                    // Update seekbar range and position
                    if let Some(ref scale) = position_scale {
                        let adj = scale.adjustment();
                        if (adj.upper() - duration).abs() > 0.5 {
                            adj.set_upper(duration);
                        }
                        adj.set_value(current_time);
                    }

                    // Update time labels
                    let show_hours = duration >= 3600.0;
                    if let Some(ref label) = current_time_label {
                        label.set_text(&format_time(current_time, show_hours));
                    }
                    if let Some(ref label) = duration_label {
                        label.set_text(&format_time(duration, show_hours));
                    }
                }

                // Sync play/pause icon
                if let Some(ref btn) = play_pause_btn {
                    let icon = if is_paused {
                        "gsubtitler-play-symbolic"
                    } else {
                        "gsubtitler-pause-symbolic"
                    };
                    btn.set_icon_name(icon);
                }

                // Update waveform spinner/done indicator
                {
                    use std::sync::atomic::Ordering;
                    let loading = waveform_loading.load(Ordering::Relaxed);
                    let has_data = waveform_data.lock().unwrap().is_some();
                    let new_state: u8 = if loading { 1 } else if has_data { 2 } else { 0 };
                    if new_state != waveform_indicator_state.get() {
                        waveform_indicator_state.set(new_state);
                        // When analysis just completed, enable indicators switch + compute scores
                        if new_state == 2 {
                            vad_analysis_done.set(true);
                            if let Some(ref list) = auto_sync_list {
                                list.set_sensitive(true);
                            }
                            if let Some(w) = window_weak.upgrade() {
                                w.compute_vad_scores();
                                w.wake_waveform();
                            }
                        }
                        if let Some(ref s) = waveform_spinner {
                            s.set_visible(new_state == 1);
                        }
                        if let Some(ref icon) = waveform_done_icon {
                            icon.set_visible(new_state == 2);
                        }
                        if let Some(ref s) = waveform_area_spinner {
                            s.set_visible(new_state == 1);
                        }
                        if let Some(ref btn) = waveform_analyze_btn {
                            btn.set_visible(new_state == 0);
                        }
                    }
                }

                // Update waveform playhead and auto-scroll
                // Waveform scroll + redraw handled by add_tick_callback at 60fps

                glib::ControlFlow::Continue
            });
        }

        // --- Sync controls (in subtitle header) ---

        if let Some(btn) = builder.object::<gtk::Button>("remove_all_sync_btn") {
            let window_weak = obj.downgrade();
            btn.connect_clicked(move |_| {
                if let Some(window) = window_weak.upgrade() {
                    window.remove_all_sync_points();
                }
            });
            self.remove_all_sync_btn.replace(Some(btn));
        }

        if let Some(btn) = builder.object::<gtk::Button>("apply_sync_btn") {
            let window_weak = obj.downgrade();
            btn.connect_clicked(move |_| {
                if let Some(window) = window_weak.upgrade() {
                    window.apply_sync();
                }
            });
            self.apply_sync_btn.replace(Some(btn));
        }

        if let Some(label) = builder.object::<gtk::Label>("sync_count_label") {
            self.sync_count_label.replace(Some(label));
        }
        if let Some(label) = builder.object::<gtk::Label>("sidebar_status_label") {
            label.set_text("No data.");
            self.sidebar_status_label.replace(Some(label));
        }
        if let Some(label) = builder.object::<gtk::Label>("sidebar_duration_label") {
            self.sidebar_duration_label.replace(Some(label));
        }

        if let Some(btn) = builder.object::<gtk::Button>("save_subtitle_btn") {
            let window_weak = obj.downgrade();
            btn.connect_clicked(move |_| {
                if let Some(window) = window_weak.upgrade() {
                    window.save_subtitle();
                }
            });
            self.save_subtitle_btn.replace(Some(btn));
        }

        // ── Source selector ────────────────────────────────────
        if let Some(group) = builder.object::<adw::ToggleGroup>("sub_source_group") {
            group.set_active_name(Some("titlovi"));
            let window_weak = obj.downgrade();
            group.connect_active_name_notify(move |g| {
                if let Some(w) = window_weak.upgrade() {
                    let imp = w.imp();
                    let name = g.active_name().map(|s| s.to_string()).unwrap_or_default();
                    let (src, label) = if name == "titlovi" {
                        (1u8, "Search Titlovi.com")
                    } else {
                        (0u8, "Search OpenSubtitles")
                    };
                    imp.sub_source.set(src);
                    if let Some(ref sb) = *imp.osub_search_btn.borrow() {
                        sb.set_label(label);
                    }
                    w.osub_clear_results();
                }
            });
            self.sub_source_group.replace(Some(group));
        }

        // ── OpenSubtitles tab ──────────────────────────────────
        if let Some(label) = builder.object::<gtk::Label>("osub_search_label") {
            self.osub_search_label.replace(Some(label));
        }
        if let Some(entry) = builder.object::<gtk::Entry>("osub_search_entry") {
            // Enter commits edit
            let window_weak = obj.downgrade();
            entry.connect_activate(move |_| {
                if let Some(window) = window_weak.upgrade() {
                    window.osub_commit_search_edit();
                }
            });
            // Escape cancels edit
            let key_ctrl = gtk::EventControllerKey::new();
            let window_weak = obj.downgrade();
            key_ctrl.connect_key_pressed(move |_, key, _, _| {
                if key == gtk::gdk::Key::Escape {
                    if let Some(window) = window_weak.upgrade() {
                        window.osub_cancel_search_edit();
                    }
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            entry.add_controller(key_ctrl);
            self.osub_search_entry.replace(Some(entry));
        }
        if let Some(btn) = builder.object::<gtk::Button>("osub_search_edit_btn") {
            let window_weak = obj.downgrade();
            btn.connect_clicked(move |_| {
                if let Some(window) = window_weak.upgrade() {
                    window.osub_toggle_search_edit();
                }
            });
            self.osub_search_edit_btn.replace(Some(btn));
        }
        if let Some(label) = builder.object::<gtk::Label>("sidebar_languages_label") {
            self.sidebar_languages_label.replace(Some(label));
            obj.update_languages_label();
        }
        if let Some(label) = builder.object::<gtk::Label>("osub_status_label") {
            self.osub_status_label.replace(Some(label));
        }
        if let Some(list) = builder.object::<gtk::ListBox>("osub_results_list") {
            // Placeholder when list is empty
            let placeholder = gtk::Label::builder()
                .label("Search OpenSubtitles to find subtitles\nfor the current video")
                .justify(gtk::Justification::Center)
                .vexpand(true)
                .valign(gtk::Align::Center)
                .margin_top(24)
                .margin_bottom(24)
                .css_classes(["dim-label"])
                .build();
            list.set_placeholder(Some(&placeholder));

            let window_weak = obj.downgrade();
            list.connect_row_selected(move |_, row| {
                if let Some(window) = window_weak.upgrade() {
                    let imp = window.imp();
                    if let Some(ref btn) = *imp.osub_download_btn.borrow() {
                        btn.set_sensitive(row.is_some());
                    }
                }
            });
            self.osub_results_list.replace(Some(list));
        }
        if let Some(btn) = builder.object::<gtk::Button>("osub_search_btn") {
            // Default source is Titlovi.com
            btn.set_label("Search Titlovi.com");
            let window_weak = obj.downgrade();
            btn.connect_clicked(move |_| {
                if let Some(window) = window_weak.upgrade() {
                    window.osub_search();
                }
            });
            self.osub_search_btn.replace(Some(btn));
        }
        if let Some(btn) = builder.object::<gtk::Button>("osub_download_btn") {
            let window_weak = obj.downgrade();
            btn.connect_clicked(move |_| {
                if let Some(window) = window_weak.upgrade() {
                    window.osub_download();
                }
            });
            self.osub_download_btn.replace(Some(btn));
        }

        // ── Tab switch: swap Save/Download buttons ─────────────
        if let Some(stack) = builder.object::<adw::ViewStack>("sidebar_view_stack") {
            let save_btn = self.save_subtitle_btn.borrow().clone();
            let dl_btn = self.osub_download_btn.borrow().clone();
            stack.connect_notify_local(Some("visible-child-name"), move |stack, _| {
                let is_subtitles = stack.visible_child_name()
                    .map_or(false, |n| n == "subtitles");
                if let Some(ref btn) = save_btn {
                    btn.set_visible(!is_subtitles);
                }
                if let Some(ref btn) = dl_btn {
                    btn.set_visible(is_subtitles);
                }
            });
        }

        // ── QC badge (Label with click gesture + Revealer) ────
        if let Some(label) = builder.object::<gtk::Label>("qc_badge_label") {
            let rev_weak: std::rc::Rc<RefCell<Option<gtk::Revealer>>> = std::rc::Rc::new(RefCell::new(None));
            let rev_weak2 = rev_weak.clone();

            let gesture = gtk::GestureClick::new();
            gesture.connect_released(move |_, _, _, _| {
                if let Some(ref rev) = *rev_weak2.borrow() {
                    rev.set_reveal_child(!rev.reveals_child());
                }
            });
            label.add_controller(gesture);
            self.qc_badge_label.replace(Some(label));

            if let Some(revealer) = builder.object::<gtk::Revealer>("qc_filter_revealer") {
                rev_weak.replace(Some(revealer.clone()));
                self.qc_filter_revealer.replace(Some(revealer));
            }

            // Create red dot indicator as overlay on ViewSwitcher area
            if let Some(overlay) = builder.object::<gtk::Overlay>("sidebar_switcher_overlay") {
                let dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                dot.add_css_class("qc-red-dot");
                dot.set_halign(gtk::Align::End);
                dot.set_valign(gtk::Align::Start);
                dot.set_margin_top(6);
                dot.set_margin_end(12);
                dot.set_visible(false);
                dot.set_can_target(false);
                overlay.add_overlay(&dot);
                self.qc_tab_dot.replace(Some(dot));
            }

            // QC filter: tri AdwToggleGroup reda po dve opcije (isti obrazac kao Sort
            // Options u torrenter-sidebar-u, standardna visina 34px). Redosled kao u
            // sidebaru (levo → desno, pa red niže), prvo "All Errors". Uvek je aktivna
            // tačno jedna opcija: redovi se međusobno isključuju (set_active(u32::MAX)
            // = nijedan aktivan u tom redu), a klik na aktivnu opciju ništa ne menja.
            // Pri svakom otvaranju panela izbor se vraća na "All Errors".
            // Invalid timestamps namerno nema filter — uvek su očigledni (na početku liste).
            // Filter modes: 0=all, 1=overlaps, 2=lines, 3=chars, 4=min_dur, 5=max_dur
            if let Some(btn_box) = builder.object::<gtk::Box>("qc_filter_buttons") {
                // (name, label, tooltip, mode)
                const ROWS: [[(&str, &str, &str, u8); 2]; 3] = [
                    [
                        ("all", "All Errors", "Highlight all QC issues", 0),
                        ("overlaps", "Overlaps", "Overlapping subs or gaps shorter than 80 ms", 1),
                    ],
                    [
                        ("chars", "Chars per Line", "Lines longer than the max chars per line", 3),
                        ("lines", "Line Count", "Subs with more than 2 lines", 2),
                    ],
                    [
                        ("min_dur", "Min Duration", "Subs shorter than the minimum duration", 4),
                        ("max_dur", "Max Duration", "Subs longer than the maximum duration", 5),
                    ],
                ];

                let groups: Vec<adw::ToggleGroup> = ROWS
                    .iter()
                    .map(|row| {
                        let group = adw::ToggleGroup::builder()
                            .homogeneous(true)
                            .can_shrink(true)
                            .hexpand(true)
                            .build();
                        for (name, label, tooltip, mode) in row {
                            // Naziv u sredini + mali broj grešaka uz desnu ivicu
                            // (popunjava ga run_qc_checks; sakriven kad je 0).
                            let title = gtk::Label::new(Some(label));
                            title.set_ellipsize(gtk::pango::EllipsizeMode::End);
                            let count = gtk::Label::new(None);
                            count.add_css_class("qc-filter-count");
                            count.set_visible(false);
                            let content = gtk::CenterBox::new();
                            content.set_center_widget(Some(&title));
                            content.set_end_widget(Some(&count));
                            content.set_margin_start(8);
                            content.set_margin_end(8);
                            self.qc_filter_count_labels.borrow_mut().push((*mode, count));
                            group.add(
                                adw::Toggle::builder()
                                    .name(*name)
                                    .child(&content)
                                    .tooltip(*tooltip)
                                    .build(),
                            );
                        }
                        btn_box.append(&group);
                        group
                    })
                    .collect();

                // Guard za programske set_active pozive (da ne okinu handler ponovo).
                let updating = Rc::new(Cell::new(false));

                // Postavi "All Errors" (prvi red, prva opcija), ostale redove isprazni.
                let select_all = {
                    let groups = groups.clone();
                    let updating = updating.clone();
                    let window_weak = obj.downgrade();
                    move || {
                        updating.set(true);
                        groups[0].set_active(0);
                        for g in &groups[1..] {
                            g.set_active(u32::MAX);
                        }
                        updating.set(false);
                        if let Some(w) = window_weak.upgrade() {
                            if w.imp().qc_filter_mode.get() != 0 {
                                w.imp().qc_filter_mode.set(0);
                                w.run_qc_checks();
                            }
                        }
                    }
                };
                select_all();

                // Pri otvaranju panela uvek kreni od "All Errors".
                if let Some(ref revealer) = *self.qc_filter_revealer.borrow() {
                    let select_all = select_all.clone();
                    revealer.connect_reveal_child_notify(move |r| {
                        if r.reveals_child() {
                            select_all();
                        }
                    });
                }

                for (i, group) in groups.iter().enumerate() {
                    let modes = ROWS[i].map(|t| t.3);
                    let others: Vec<adw::ToggleGroup> = groups
                        .iter()
                        .enumerate()
                        .filter(|(j, _)| *j != i)
                        .map(|(_, g)| g.clone())
                        .collect();
                    let window_weak = obj.downgrade();
                    let updating_c = updating.clone();
                    group.connect_active_notify(move |group| {
                        if updating_c.get() {
                            return;
                        }
                        // u32::MAX (nijedan aktivan u ovom redu) → nema moda.
                        let Some(&mode) = modes.get(group.active() as usize) else {
                            return;
                        };
                        updating_c.set(true);
                        for o in &others {
                            o.set_active(u32::MAX);
                        }
                        updating_c.set(false);
                        if let Some(w) = window_weak.upgrade() {
                            w.imp().qc_filter_mode.set(mode);
                            w.run_qc_checks();
                        }
                    });
                }
            }
        }

        // ── Invalid timestamps check ───────────────────────────
        if let Some(row) = builder.object::<adw::ActionRow>("invalid_ts_status_row") {
            self.invalid_ts_status_row.replace(Some(row));
        }
        if let Some(icon) = builder.object::<gtk::Image>("invalid_ts_status_icon") {
            self.invalid_ts_status_icon.replace(Some(icon));
        }
        if let Some(btn) = builder.object::<gtk::Button>("fix_invalid_ts_button") {
            let window_weak = obj.downgrade();
            btn.connect_clicked(move |_| {
                if let Some(window) = window_weak.upgrade() {
                    window.fix_invalid_timestamps();
                }
            });
            self.fix_invalid_ts_button.replace(Some(btn));
        }

        // ── Overlap check ──────────────────────────────────────
        if let Some(row) = builder.object::<adw::ActionRow>("overlap_status_row") {
            self.overlap_status_row.replace(Some(row));
        }
        if let Some(icon) = builder.object::<gtk::Image>("overlap_status_icon") {
            self.overlap_status_icon.replace(Some(icon));
        }
        if let Some(btn) = builder.object::<gtk::Button>("fix_overlap_button") {
            let window_weak = obj.downgrade();
            btn.connect_clicked(move |_| {
                if let Some(window) = window_weak.upgrade() {
                    window.fix_overlaps();
                }
            });
            self.fix_overlap_button.replace(Some(btn));
        }

        // ── Line count check ─────────────────────────────────────
        if let Some(row) = builder.object::<adw::ActionRow>("line_count_status_row") {
            self.line_count_status_row.replace(Some(row));
        }
        if let Some(icon) = builder.object::<gtk::Image>("line_count_status_icon") {
            self.line_count_status_icon.replace(Some(icon));
        }
        if let Some(btn) = builder.object::<gtk::Button>("fix_line_count_button") {
            let window_weak = obj.downgrade();
            btn.connect_clicked(move |_| {
                if let Some(window) = window_weak.upgrade() {
                    window.fix_line_counts();
                }
            });
            self.fix_line_count_button.replace(Some(btn));
        }

        // ── Char count check ─────────────────────────────────────
        if let Some(row) = builder.object::<adw::ActionRow>("char_count_status_row") {
            self.char_count_status_row.replace(Some(row));
        }
        if let Some(icon) = builder.object::<gtk::Image>("char_count_status_icon") {
            self.char_count_status_icon.replace(Some(icon));
        }
        if let Some(btn) = builder.object::<gtk::Button>("fix_char_count_button") {
            let window_weak = obj.downgrade();
            btn.connect_clicked(move |_| {
                if let Some(window) = window_weak.upgrade() {
                    window.fix_char_counts();
                }
            });
            self.fix_char_count_button.replace(Some(btn));
        }

        // ── Min duration check ───────────────────────────────────
        if let Some(row) = builder.object::<adw::ActionRow>("min_duration_status_row") {
            self.min_duration_status_row.replace(Some(row));
        }
        if let Some(icon) = builder.object::<gtk::Image>("min_duration_status_icon") {
            self.min_duration_status_icon.replace(Some(icon));
        }
        if let Some(btn) = builder.object::<gtk::Button>("fix_min_duration_button") {
            let window_weak = obj.downgrade();
            btn.connect_clicked(move |_| {
                if let Some(window) = window_weak.upgrade() {
                    window.fix_min_duration();
                }
            });
            self.fix_min_duration_button.replace(Some(btn));
        }

        // ── Max duration check ───────────────────────────────────
        if let Some(row) = builder.object::<adw::ActionRow>("max_duration_status_row") {
            self.max_duration_status_row.replace(Some(row));
        }
        if let Some(icon) = builder.object::<gtk::Image>("max_duration_status_icon") {
            self.max_duration_status_icon.replace(Some(icon));
        }
        if let Some(btn) = builder.object::<gtk::Button>("fix_max_duration_button") {
            let window_weak = obj.downgrade();
            btn.connect_clicked(move |_| {
                if let Some(window) = window_weak.upgrade() {
                    window.fix_max_duration();
                }
            });
            self.fix_max_duration_button.replace(Some(btn));
        }

        // Re-render colored language labels when theme changes (light↔dark)
        let window_weak = obj.downgrade();
        adw::StyleManager::default().connect_dark_notify(move |_| {
            if let Some(w) = window_weak.upgrade() {
                let titlovi_results = w.imp().titlovi_results.borrow().clone();
                if !titlovi_results.is_empty() {
                    w.titlovi_populate_results(&titlovi_results);
                }
                let osub_results = w.imp().osub_results.borrow().clone();
                if !osub_results.is_empty() {
                    w.osub_populate_results(&osub_results);
                }
            }
        });

        // Setup actions
        obj.setup_actions();
    }
}

fn format_time(seconds: f64, show_hours: bool) -> String {
    let total_secs = seconds as i32;
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    let s = total_secs % 60;
    if show_hours {
        format!("{:01}:{:02}:{:02}", h, m, s)
    } else {
        format!("{:02}:{:02}", m, s)
    }
}

impl WidgetImpl for GSubtitlerWindow {}
impl WindowImpl for GSubtitlerWindow {
    fn close_request(&self) -> glib::Propagation {
        let obj = self.obj();
        // Clean up temp subtitle and waveform WAV files
        obj.cleanup_temp_subtitle();
        crate::waveform::kill_running_extraction();
        crate::window::GSubtitlerWindow::cleanup_waveform_wav();
        let w = obj.width();
        let h = obj.height();
        if let Ok(mut s) = crate::settings::SETTINGS.lock() {
            s.window_width = w;
            s.window_height = h;
            s.save();
        }
        self.parent_close_request()
    }
}
impl ApplicationWindowImpl for GSubtitlerWindow {}
impl AdwApplicationWindowImpl for GSubtitlerWindow {}

/// Build a recent files popover for video or subtitle files.
pub fn build_recent_popover(is_video: bool, window_weak: glib::WeakRef<super::GSubtitlerWindow>) -> gtk::Popover {
    use std::rc::Rc;

    let popover = gtk::Popover::new();
    popover.set_has_arrow(true);

    let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
    outer.set_width_request(360);
    outer.set_margin_top(4);
    outer.set_margin_bottom(8);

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

    outer.append(&search_row);
    outer.append(&scroll);
    outer.append(&clear_btn);
    popover.set_child(Some(&outer));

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
                        window.load_video(&std::path::PathBuf::from(&file_path));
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

    popover
}
