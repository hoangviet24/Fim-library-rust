mod helpers;
mod settings;

use std::collections::{HashMap, HashSet};
use std::env;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{
    vec2, Align, CentralPanel, Color32, ColorImage, Context, IconData, Key, Layout, RichText,
    Sense, TextureHandle, TextureOptions, ViewportBuilder, ViewportCommand,
};

use self::helpers::{
    clean_movie_title, is_subtitle_file, load_image_texture, load_thumb_and_backdrop,
    resolve_screenshot_dir, save_clean_screenshot, set_display_keep_awake,
};
use self::settings::{restore_user_settings, save_user_settings as persist_user_settings};

use crate::config::{
    AppConfig, APP_NAME, APP_USER_MODEL_ID, VALID_VIDEO_EXTENSIONS,
};
use crate::database::HistoryDatabase;
use crate::filesystem::{
    measure_thumb_cache, open_in_explorer_safely, register_windows_open_with, run_local_cleanup,
    safe_delete_file, safe_rename_file, spawn_background_housekeeper,
    spawn_single_instance_listener, try_forward_to_running_instance, FolderWatcher, IpcEvent,
    SEGMENTS_MAX_AGE_DAYS, THUMB_MAX_AGE_DAYS, THUMB_MAX_BYTES,
};
use crate::history::HistoryService;
use crate::library::VideoLibrary;
use crate::player::{
    detect_segments_from_chapters, invalidate_metadata_cache, ChapterMarker, EpisodeSegments,
    MediaEngine, PlayerState, SegmentAnalysisWorker, SegmentPrompt, TrackOption,
};
use crate::playlist::PlaylistManager;
use crate::security::{
    clear_application_data, sanitize_for_log, validate_directory_path, validate_media_input,
    validate_new_filename, validate_video_path, verify_runtime_integrity, AuthorizedScope,
    ErrorCode,
};
use crate::thumbnail::{
    find_sidecar_poster, get_cached_thumbnail, invalidate_thumbnail, is_image_file_mostly_black,
    relocate_thumbnail, save_live_frame_thumbnail, PreviewManager, ThumbnailWorker,
};
use crate::ui::controls::{
    render_seek_preview_popup, ControlsAction, ControlsBarProps, ControlsBarState,
};
use crate::ui::dialogs::{DialogOutcome, ModalManager, PropertiesModal};
use crate::ui::floating::{
    draw_video_with_fit_mode, render_popout_placeholder, show_floating_mini_player, VideoFitMode,
};
use crate::ui::fullscreen::{is_hwnd_foreground, FullscreenController};
use crate::ui::icons::{icon_text_button, Icon, IconButtonStyle};
use crate::ui::landing::{
    render_library_home, render_settings_modal, render_update_modal, LandingAction,
    LibraryVideoItem, LibraryViewState, SettingsModalState,
};
use crate::ui::overlay::{
    render_segment_prompt, OsdToast, OverlayAction, OverlayController, OverlayMode,
    SegmentPromptAction,
};
use crate::ui::sidebar::{render_playlist_sidebar, PlaylistDensity, SidebarAction};
use crate::ui::theme::{
    apply_win32_window_polish, border_subtle, configure_fluent_theme, extract_hwnd,
    load_viewport_icon, set_process_app_user_model_id, COLOR_BG_APP, COLOR_TEXT_PRIMARY,
};
use crate::updater::{apply_downloaded_update, open_releases_page, UpdateManager};
use crate::utils::normalize_path_key;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveView {
    Landing,
    Player,
}

/// Top-level CLI + Native GUI entry point.
pub fn run_cli_and_gui() -> eframe::Result<()> {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .try_init();

    set_process_app_user_model_id(APP_USER_MODEL_ID);
    let cfg = AppConfig::load();

    let args: Vec<String> = env::args().collect();

    if args.iter().any(|a| a == "--clear-app-data") {
        let rep = clear_application_data(&cfg.user_data_dir, true);
        let removed_txt = if rep.removed.is_empty() {
            "(trống)".to_string()
        } else {
            rep.removed.join(", ")
        };
        println!("Đã xóa dữ liệu ứng dụng: {removed_txt}");
        if !rep.errors.is_empty() {
            eprintln!(
                "Cảnh báo: {}",
                sanitize_for_log(&rep.errors.join("; "))
            );
            std::process::exit(1);
        }
        std::process::exit(0);
    }

    if args.iter().any(|a| a == "--register-open-with") {
        let icon_p = cfg.logo_ico_path();
        match register_windows_open_with(&cfg.exe_path, &icon_p) {
            Ok(()) => {
                println!("Đăng ký Windows Open With thành công!");
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("Đăng ký Windows Open With thất bại: {}", sanitize_for_log(&e));
                std::process::exit(1);
            }
        }
    }

    if args.iter().any(|a| a == "--verify-self") {
        let integrity = verify_runtime_integrity(&cfg.base_dir);
        let vlc_ok = crate::player::VlcApi::global(&cfg.vlc_dir).is_ok();
        let db_ok = HistoryDatabase::open(
            &cfg.db_file,
            &cfg.backup_dir,
            Some(cfg.legacy_json_file.clone()),
            5,
        )
        .is_ok();
        println!(
            "SELF_CHECK mode={:?} data_dir={} integrity_ok={} vlc_ok={} db_ok={}",
            cfg.mode,
            cfg.user_data_dir.display(),
            integrity.ok,
            vlc_ok,
            db_ok
        );
        std::process::exit(if integrity.ok && vlc_ok && db_ok { 0 } else { 1 });
    }

    let integrity = verify_runtime_integrity(&cfg.base_dir);
    if !integrity.ok {
        for warn in &integrity.warnings {
            tracing::warn!("[Integrity] {}", sanitize_for_log(warn));
        }
    }

    let mut startup_video: Option<PathBuf> = None;
    let mut startup_cli_error: Option<String> = None;
    if let Some(raw_arg) = args.get(1) {
        let cleaned = raw_arg.trim_matches(|c| c == '"' || c == '\'');
        if !cleaned.is_empty() && !cleaned.starts_with("--") {
            match validate_video_path(cleaned, VALID_VIDEO_EXTENSIONS) {
                Ok(valid) => startup_video = Some(valid),
                Err(e) => startup_cli_error = Some(sanitize_for_log(&e.to_string())),
            }
        }
    }

    // Single-Instance IPC check: forward media target to existing instance and exit cleanly
    if try_forward_to_running_instance(startup_video.as_deref()) {
        std::process::exit(0);
    }

    let app_icon = load_viewport_icon(&cfg.assets_dir);
    let mut viewport = ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_inner_size([1180.0, 780.0])
        .with_min_inner_size([850.0, 550.0])
        .with_drag_and_drop(true);

    if let Some(ref ic) = app_icon {
        viewport = viewport.with_icon(Arc::clone(ic));
    }

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        APP_NAME,
        native_options,
        Box::new(move |cc| {
            configure_fluent_theme(&cc.egui_ctx);
            // Heroicons SVG rasterizer (resvg) for the unified icon set
            egui_extras::install_image_loaders(&cc.egui_ctx);
            Ok(Box::new(FluentPlayerApp::new(
                cc,
                cfg,
                app_icon,
                startup_video,
                startup_cli_error,
            )))
        }),
    )
}

pub struct FluentPlayerApp {
    config: AppConfig,
    app_icon: Option<Arc<IconData>>,
    win32_polished: bool,
    hwnd: Option<isize>,

    view: ActiveView,
    folder_label: String,
    file_scope: AuthorizedScope,
    history: HistoryService,
    playlist: PlaylistManager,
    player: MediaEngine,

    current_video_path: Option<PathBuf>,
    pending_resume_ms: Option<i64>,
    ended_handled_for: Option<PathBuf>,

    video_texture: Option<TextureHandle>,
    last_video_frame_seq: u64,
    video_aspect: f32,

    logo_texture: Option<TextureHandle>,
    thumb_worker: ThumbnailWorker,
    thumb_textures: HashMap<String, TextureHandle>,
    ambient_backdrop_textures: HashMap<String, TextureHandle>,
    healed_thumb_keys: std::collections::HashSet<String>,
    preview_manager: PreviewManager,
    preview_texture: Option<TextureHandle>,
    last_preview_key: Option<(String, u64)>,

    cached_sub_tracks: Vec<TrackOption>,
    cached_audio_tracks: Vec<TrackOption>,
    cached_chapters: Vec<ChapterMarker>,
    current_segments: EpisodeSegments,
    segment_worker: SegmentAnalysisWorker,
    segment_analysis_queued: bool,
    next_prompt_dismissed_for: Option<String>,
    last_track_poll: Instant,
    media_key_prev_down: [bool; 4],

    controls_state: ControlsBarState,
    main_overlay: OverlayController,
    popout_overlay: OverlayController,
    fullscreen: FullscreenController,
    fullscreen_keep_player_ui: bool,
    is_playlist_visible: bool,
    playlist_width: f32,
    playlist_density: PlaylistDensity,
    playlist_last_active: Instant,
    is_popout_open: bool,

    modals: ModalManager,
    settings_modal: SettingsModalState,
    auto_detect_segments: bool,
    video_fit_mode: VideoFitMode,
    is_looping: bool,
    osd_toast: OsdToast,
    keep_awake_active: bool,
    saved_folders: Vec<PathBuf>,
    folder_watcher: FolderWatcher,
    hidden_library_keys: HashSet<String>,
    favorites: HashSet<String>,
    library_items: Vec<LibraryVideoItem>,
    library_view: LibraryViewState,
    updater: UpdateManager,
    ipc_rx: Option<Receiver<IpcEvent>>,
    last_tick: Instant,
}

impl FluentPlayerApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        config: AppConfig,
        app_icon: Option<Arc<IconData>>,
        startup_video: Option<PathBuf>,
        startup_cli_error: Option<String>,
    ) -> Self {
        let ctx = cc.egui_ctx.clone();

        let db = match HistoryDatabase::open(
            &config.db_file,
            &config.backup_dir,
            Some(config.legacy_json_file.clone()),
            5,
        ) {
            Ok(db) => Some(Arc::new(db)),
            Err(err) => {
                tracing::error!("Database init warning: {}", sanitize_for_log(&err));
                None
            }
        };
        let history = HistoryService::new(db);

        let player = MediaEngine::new(&config.vlc_dir);
        let ctx_video = ctx.clone();
        player.set_repaint_callback(Arc::new(move || {
            ctx_video.request_repaint();
        }));

        let ctx_thumb = ctx.clone();
        let thumb_worker = ThumbnailWorker::new(
            config.thumb_cache_dir.clone(),
            config.vlc_dir.clone(),
            Arc::new(move || ctx_thumb.request_repaint()),
        );

        let ctx_prev = ctx.clone();
        let preview_manager = PreviewManager::new(
            config.vlc_dir.clone(),
            Arc::new(move || ctx_prev.request_repaint()),
        );

        let ctx_ipc = ctx.clone();
        let ipc_rx = spawn_single_instance_listener(Box::new(move || {
            ctx_ipc.request_repaint();
        }));

        // Register Windows Open With in background for Installed mode only (never in Portable mode)
        if !config.is_portable() {
            let exe_bg = config.exe_path.clone();
            let ico_bg = config.logo_ico_path();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(900));
                let _ = register_windows_open_with(&exe_bg, &ico_bg);
            });
        }

        let logo_texture = load_image_texture(&ctx, "fmp_logo", &config.logo_png_path());
        let mut modals = ModalManager::default();
        if let Some(err) = startup_cli_error {
            modals.open_message("Không thể mở tệp video", err);
        }
        if let Some(ref warn) = config.storage_warning {
            modals.open_message("Cảnh báo quyền ghi dữ liệu", sanitize_for_log(warn));
        }

        let ctx_seg = ctx.clone();
        let segment_worker = SegmentAnalysisWorker::new(
            config.vlc_dir.clone(),
            Arc::new(move || ctx_seg.request_repaint()),
        );

        let mut app = Self {
            config,
            app_icon,
            win32_polished: false,
            hwnd: None,
            view: ActiveView::Landing,
            folder_label: "Chưa mở thư mục".to_string(),
            file_scope: AuthorizedScope::new(),
            history,
            playlist: PlaylistManager::new(),
            player,
            current_video_path: None,
            pending_resume_ms: None,
            ended_handled_for: None,
            video_texture: None,
            last_video_frame_seq: 0,
            video_aspect: 16.0 / 9.0,
            logo_texture,
            thumb_worker,
            thumb_textures: HashMap::new(),
            ambient_backdrop_textures: HashMap::new(),
            healed_thumb_keys: std::collections::HashSet::new(),
            preview_manager,
            preview_texture: None,
            last_preview_key: None,
            cached_sub_tracks: Vec::new(),
            cached_audio_tracks: Vec::new(),
            cached_chapters: Vec::new(),
            current_segments: EpisodeSegments::default(),
            segment_worker,
            segment_analysis_queued: false,
            next_prompt_dismissed_for: None,
            last_track_poll: Instant::now() - Duration::from_secs(5),
            media_key_prev_down: [false; 4],
            controls_state: ControlsBarState::default(),
            main_overlay: OverlayController::default(),
            popout_overlay: OverlayController::default(),
            fullscreen: FullscreenController::default(),
            fullscreen_keep_player_ui: false,
            is_playlist_visible: true,
            playlist_width: 345.0,
            playlist_density: PlaylistDensity::Comfortable,
            playlist_last_active: Instant::now(),
            is_popout_open: false,
            modals,
            settings_modal: SettingsModalState::default(),
            auto_detect_segments: true,
            video_fit_mode: VideoFitMode::Fit,
            is_looping: false,
            osd_toast: OsdToast::default(),
            keep_awake_active: false,
            saved_folders: Vec::new(),
            folder_watcher: {
                let ctx_w = ctx.clone();
                FolderWatcher::new(Arc::new(move || ctx_w.request_repaint()))
            },
            hidden_library_keys: HashSet::new(),
            favorites: HashSet::new(),
            library_items: Vec::new(),
            library_view: LibraryViewState::default(),
            updater: UpdateManager::default(),
            ipc_rx,
            last_tick: Instant::now(),
        };

        restore_user_settings(
            &app.history,
            &mut app.player,
            &mut app.playlist_width,
            &mut app.playlist_density,
            &mut app.library_view,
            &mut app.auto_detect_segments,
        );

        // Restore persisted Film Library folders, favorites & hidden exclusions in local offline mode
        app.hidden_library_keys = app.history.load_hidden_library_videos();
        app.favorites = app.history.load_favorites();
        let persisted = app.history.load_library_folders();
        for dir in persisted {
            if dir.is_dir() {
                if let Ok(safe_dir) = validate_directory_path(&dir.to_string_lossy()) {
                    let _ = app.file_scope.authorize_directory(&safe_dir);
                    app.saved_folders.push(safe_dir);
                }
            }
        }
        if !app.saved_folders.is_empty() {
            app.folder_watcher.set_folders(&app.saved_folders);
            app.rescan_saved_library(&ctx);
        }

        // Launch quiet background housekeeper 5s after startup (temp WAVs, 60d/150MB LRU thumbs, 90d segments)
        let active_paths: Vec<PathBuf> = app.library_items.iter().map(|it| it.path.clone()).collect();
        spawn_background_housekeeper(
            app.config.thumb_cache_dir.clone(),
            active_paths,
            app.history.db_handle(),
        );

        // Non-blocking background check for newer GitHub Releases (silent if offline)
        let ctx_upd = ctx.clone();
        app.updater
            .start_check(app.config.mode, Arc::new(move || ctx_upd.request_repaint()));

        if let Some(v_path) = startup_video {
            app.play_single_file(&ctx, &v_path);
        }

        app
    }

    // -------------------- NAVIGATION & MEDIA LOADING --------------------

    fn show_landing_page(&mut self, ctx: &Context) {
        if self.fullscreen.is_active() {
            self.fullscreen.exit(ctx, self.hwnd);
        }
        self.main_overlay.hide_immediately(false);
        self.controls_state.close_popups();
        self.flush_current_progress();
        self.player.pause();
        self.view = ActiveView::Landing;
    }

    fn open_folder_dialog(&mut self, ctx: &Context) {
        if let Some(folder) = rfd::FileDialog::new().set_title("Chọn thư mục phim").pick_folder() {
            self.load_folder(ctx, &folder);
        }
    }

    fn open_file_dialog(&mut self, ctx: &Context) {
        let exts: Vec<&str> = VALID_VIDEO_EXTENSIONS
            .iter()
            .map(|e| e.trim_start_matches('.'))
            .collect();
        if let Some(file) = rfd::FileDialog::new()
            .set_title("Chọn tệp video")
            .add_filter("Video Files", &exts)
            .pick_file()
        {
            self.play_single_file(ctx, &file);
        }
    }

    fn handle_dropped_path(&mut self, ctx: &Context, path: &Path) {
        if path.is_dir() {
            match validate_directory_path(&path.to_string_lossy()) {
                Ok(safe_dir) => self.load_folder(ctx, &safe_dir),
                Err(e) => self
                    .modals
                    .open_message("Đường dẫn không hợp lệ", sanitize_for_log(&e.to_string())),
            }
        } else if is_subtitle_file(path) && self.current_video_path.is_some() {
            match self.player.add_subtitle_file(path) {
                Ok(()) => self.refresh_playback_tracks(),
                Err(e) => self
                    .modals
                    .open_message("Không thể nạp phụ đề", sanitize_for_log(&e)),
            }
        } else {
            match validate_media_input(&path.to_string_lossy(), VALID_VIDEO_EXTENSIONS) {
                Ok(safe_file) => self.play_single_file(ctx, &safe_file),
                Err(e) => self
                    .modals
                    .open_message("Đường dẫn không hợp lệ", sanitize_for_log(&e.to_string())),
            }
        }
    }

    fn open_subtitle_dialog(&mut self) {
        if let Some(file) = rfd::FileDialog::new()
            .set_title("Chọn tệp phụ đề")
            .add_filter("Subtitle Files", &["srt", "ass", "ssa", "vtt", "sub"])
            .pick_file()
        {
            match self.player.add_subtitle_file(&file) {
                Ok(()) => self.refresh_playback_tracks(),
                Err(e) => self
                    .modals
                    .open_message("Không thể nạp phụ đề", sanitize_for_log(&e)),
            }
        }
    }

    fn refresh_playback_tracks(&mut self) {
        self.cached_sub_tracks = self.player.subtitle_tracks();
        self.cached_audio_tracks = self.player.audio_tracks();
        self.cached_chapters = self.player.chapter_markers();
        self.last_track_poll = Instant::now();

        let total_ms = self.player.length_ms();
        if let Some(ref cur_path) = self.current_video_path.clone() {
            if total_ms > 0 {
                // Tier 1: Instant 0ms detection from container chapter markers
                if !self.current_segments.has_any() && !self.cached_chapters.is_empty() {
                    let ch_seg = detect_segments_from_chapters(&self.cached_chapters, total_ms);
                    if ch_seg.has_any() {
                        self.history.save_episode_segments(
                            cur_path,
                            ch_seg.op_start_ms,
                            ch_seg.op_end_ms,
                            ch_seg.ed_start_ms,
                            ch_seg.ed_end_ms,
                        );
                        self.current_segments = ch_seg;
                    }
                }
                // Tier 2: Parallel offline cross-episode audio fingerprinting for current episode OR quiet pre-scan of next episode!
                if self.auto_detect_segments && !self.segment_analysis_queued && total_ms >= 180_000 {
                    if !self.current_segments.has_any() {
                        if let Some(sibling) =
                            self.playlist.next_episode().or_else(|| self.playlist.prev_episode())
                        {
                            if sibling != *cur_path && sibling.is_file() {
                                self.segment_analysis_queued = true;
                                self.segment_worker
                                    .request_analysis(cur_path.clone(), sibling, total_ms);
                            }
                        }
                    } else if let Some(next_ep) = self.playlist.next_episode() {
                        // Current episode already cached -> quietly pre-scan the NEXT episode so it opens in 0ms!
                        if next_ep != *cur_path
                            && next_ep.is_file()
                            && self.history.load_episode_segments(&next_ep).is_none()
                        {
                            self.segment_analysis_queued = true;
                            self.segment_worker
                                .request_analysis(next_ep, cur_path.clone(), total_ms);
                        }
                    }
                }
            }
        }
    }

    fn save_user_settings(&self) {
        persist_user_settings(
            &self.history,
            &self.player,
            self.playlist_width,
            self.playlist_density,
            &self.library_view,
            self.auto_detect_segments,
        );
    }

    fn load_folder(&mut self, ctx: &Context, root_folder: &Path) {
        let lib = match VideoLibrary::from_directory(root_folder) {
            Ok(lib) => lib,
            Err(e) => {
                self.modals
                    .open_message("Không thể mở thư mục", sanitize_for_log(&e.to_string()));
                return;
            }
        };
        if lib.is_empty() {
            self.modals.open_message(
                "Không tìm thấy video",
                "Thư mục đã chọn không chứa tệp video hợp lệ nào.",
            );
            return;
        }

        let _ = self.file_scope.authorize_directory(root_folder);
        self.history.add_library_folder(root_folder);
        let norm_new = normalize_path_key(root_folder);
        if !self
            .saved_folders
            .iter()
            .any(|p| normalize_path_key(p) == norm_new)
        {
            self.saved_folders.push(root_folder.to_path_buf());
        }

        self.rescan_saved_library(ctx);

        // Open Film Library view instead of auto-playing the first video
        if self.fullscreen.is_active() {
            self.fullscreen.exit(ctx, self.hwnd);
        }
        self.main_overlay.hide_immediately(false);
        self.controls_state.close_popups();
        self.flush_current_progress();
        self.player.pause();
        self.library_view.selected_group = None;
        self.view = ActiveView::Landing;
    }

    fn remove_library_folder(&mut self, ctx: &Context, folder: &Path) {
        let target_norm = normalize_path_key(folder);
        self.saved_folders
            .retain(|p| normalize_path_key(p) != target_norm);
        self.history.remove_library_folder(folder);
        self.library_view.selected_group = None;
        self.rescan_saved_library(ctx);
    }

    fn rescan_saved_library(&mut self, ctx: &Context) {
        self.folder_watcher.set_folders(&self.saved_folders);
        let mut items = Vec::new();
        let mut seen = std::collections::HashSet::new();

        for folder in &self.saved_folders {
            if !folder.is_dir() {
                continue;
            }
            let Ok(lib) = VideoLibrary::from_directory(folder) else {
                continue;
            };
            let folder_short = folder
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Thư viện")
                .to_string();

            for (grp, files) in lib.groups {
                let display_grp = if grp == "Thư mục gốc" {
                    folder_short.clone()
                } else {
                    grp
                };
                for p in files {
                    let norm_key = normalize_path_key(&p);
                    if self.hidden_library_keys.contains(&norm_key) || !seen.insert(norm_key.clone()) {
                        continue;
                    }
                    let display_name = clean_movie_title(&p);
                    let format_label = p
                        .extension()
                        .and_then(|s| s.to_str())
                        .map(|s| s.to_ascii_uppercase())
                        .unwrap_or_default();
                    let meta = std::fs::metadata(&p).ok();
                    let file_size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                    let modified_ts = meta
                        .as_ref()
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs_f64())
                        .unwrap_or(0.0);
                    let created_ts = meta
                        .as_ref()
                        .and_then(|m| m.created().ok())
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs_f64())
                        .unwrap_or(modified_ts);
                    items.push(LibraryVideoItem {
                        path: p,
                        norm_key,
                        display_name,
                        group_name: display_grp.clone(),
                        root_folder: folder.clone(),
                        file_size,
                        format_label,
                        created_ts,
                        modified_ts,
                        duration_ms: None,
                        resolution: None,
                    });
                }
            }
        }

        self.library_items = items;
        self.queue_missing_thumbnails_for_paths(
            ctx,
            self.library_items
                .iter()
                .map(|it| (it.norm_key.clone(), it.path.clone()))
                .collect(),
        );
    }

    fn play_from_library(&mut self, ctx: &Context, video_path: &Path) {
        let target_norm = normalize_path_key(video_path);
        if let Some(found) = self
            .library_items
            .iter()
            .find(|it| it.norm_key == target_norm)
            .cloned()
        {
            if let Ok(lib) = VideoLibrary::from_directory(&found.root_folder) {
                let _ = self.file_scope.authorize_directory(&found.root_folder);
                self.folder_label = lib.root_folder_label;
                self.playlist.set_groups(lib.groups);
                self.playlist.select_episode(&found.path);
                self.view = ActiveView::Player;
                self.queue_missing_thumbnails_for_current_group(ctx);
                self.play_video_file(ctx, &found.path);
                return;
            }
        }
        self.play_single_file(ctx, video_path);
    }

    fn play_single_file(&mut self, ctx: &Context, file_path: &Path) {
        let (safe_file, lib) = match VideoLibrary::from_single_file(file_path) {
            Ok(res) => res,
            Err(e) => {
                self.modals
                    .open_message("Không thể mở tệp video", sanitize_for_log(&e.to_string()));
                return;
            }
        };

        for (_, list) in &lib.groups {
            self.file_scope.authorize_files(list);
        }
        self.folder_label = lib.root_folder_label;
        self.playlist.set_groups(lib.groups);
        self.view = ActiveView::Player;
        self.queue_missing_thumbnails_for_current_group(ctx);
        self.play_video_file(ctx, &safe_file);
    }

    fn play_video_file(&mut self, _ctx: &Context, file_path: &Path) {
        self.flush_current_progress();

        let safe_path = match validate_media_input(&file_path.to_string_lossy(), VALID_VIDEO_EXTENSIONS) {
            Ok(p) => p,
            Err(e) => {
                self.modals.open_message(
                    "Không thể phát video",
                    format!(
                        "Tệp video không tồn tại hoặc không hợp lệ:\n{}",
                        sanitize_for_log(&e.to_string())
                    ),
                );
                return;
            }
        };

        if let Err(err) = self.player.load_media(&safe_path) {
            self.modals.open_message(
                "Không thể phát video",
                format!(
                    "Ứng dụng không thể giải mã tệp video này:\n{}",
                    sanitize_for_log(&err)
                ),
            );
            return;
        }

        self.current_video_path = Some(safe_path.clone());
        self.ended_handled_for = None;
        self.cached_sub_tracks.clear();
        self.cached_audio_tracks.clear();
        self.cached_chapters.clear();
        self.segment_worker.cancel_pending();
        self.segment_analysis_queued = false;
        self.next_prompt_dismissed_for = None;
        self.current_segments = self
            .history
            .load_episode_segments(&safe_path)
            .map(EpisodeSegments::from_tuple)
            .unwrap_or_default();
        self.last_track_poll = Instant::now() - Duration::from_secs(5);
        self.playlist.select_episode(&safe_path);
        self.player.play();

        let resume_sec = self.history.get_resume_seconds(&safe_path);
        self.pending_resume_ms = if resume_sec > 1.0 {
            Some((resume_sec * 1000.0).round() as i64)
        } else {
            None
        };
    }

    fn flush_current_progress(&mut self) {
        if let Some(ref cur) = self.current_video_path.clone() {
            self.history.flush_file(cur);
        }
    }

    fn queue_missing_thumbnails_for_current_group(&mut self, ctx: &Context) {
        let pairs = self
            .playlist
            .all_episodes()
            .into_iter()
            .map(|ep| (ep.norm_key.clone(), ep.path.clone()))
            .collect();
        self.queue_missing_thumbnails_for_paths(ctx, pairs);
    }

    fn queue_missing_thumbnails_for_paths(&mut self, ctx: &Context, items: Vec<(String, PathBuf)>) {
        let mut missing = Vec::new();
        for (norm_key, path) in items {
            if self.thumb_textures.contains_key(&norm_key) {
                continue;
            }
            if let Some(sidecar) = find_sidecar_poster(&path) {
                if let Some((tex, blur_tex)) =
                    load_thumb_and_backdrop(ctx, &norm_key, &sidecar)
                {
                    self.thumb_textures.insert(norm_key.clone(), tex);
                    self.ambient_backdrop_textures.insert(norm_key, blur_tex);
                    continue;
                }
            }
            if let Some(cached) = get_cached_thumbnail(&path, &self.config.thumb_cache_dir) {
                if !is_image_file_mostly_black(&cached) {
                    if let Some((tex, blur_tex)) =
                        load_thumb_and_backdrop(ctx, &norm_key, &cached)
                    {
                        self.thumb_textures.insert(norm_key.clone(), tex);
                        self.ambient_backdrop_textures.insert(norm_key, blur_tex);
                        continue;
                    }
                } else {
                    // Self-heal old black cached thumbnails from earlier builds
                    invalidate_thumbnail(&path, &self.config.thumb_cache_dir);
                }
            }
            missing.push(path);
        }
        if !missing.is_empty() {
            self.thumb_worker.set_tasks(missing);
        }
    }

    // -------------------- PLAYLIST MANAGEMENT WORKFLOWS --------------------

    fn add_videos_to_playlist(&mut self, ctx: &Context) {
        let exts: Vec<&str> = VALID_VIDEO_EXTENSIONS
            .iter()
            .map(|e| e.trim_start_matches('.'))
            .collect();
        let Some(files) = rfd::FileDialog::new()
            .set_title("Thêm video vào danh sách phát")
            .add_filter("Video Files", &exts)
            .pick_files()
        else {
            return;
        };

        let mut valid_paths = Vec::new();
        let mut rejected = Vec::new();
        for raw in files {
            match validate_media_input(&raw.to_string_lossy(), VALID_VIDEO_EXTENSIONS) {
                Ok(v) => valid_paths.push(v),
                Err(e) => {
                    let name = raw
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("file");
                    rejected.push(format!("{name}: {e}"));
                }
            }
        }

        if !rejected.is_empty() {
            let summary = rejected.into_iter().take(5).collect::<Vec<_>>().join("\n");
            self.modals.open_message(
                "Một số tệp không hợp lệ",
                format!(
                    "Các tệp sau bị từ chối vì không hợp lệ hoặc không an toàn:\n\n{}",
                    sanitize_for_log(&summary)
                ),
            );
        }

        if valid_paths.is_empty() {
            return;
        }

        self.file_scope.authorize_files(&valid_paths);
        let added = self.playlist.add_videos(&valid_paths);
        for p in &added {
            self.thumb_worker.enqueue(p.clone());
        }
        if self.current_video_path.is_none() {
            if let Some(first) = added.first() {
                self.play_video_file(ctx, first);
            }
        }
    }

    fn execute_rename(
        &mut self,
        ctx: &Context,
        old_path: &Path,
        new_name_raw: &str,
        ext: &str,
    ) {
        if new_name_raw.is_empty() {
            return;
        }
        let validated_name = match validate_new_filename(new_name_raw, ext) {
            Ok(n) => n,
            Err(e) => {
                self.modals
                    .open_message("Tên tệp không hợp lệ", e.to_string());
                return;
            }
        };

        if old_path.file_name().and_then(|s| s.to_str()) == Some(validated_name.as_str()) {
            return;
        }

        let old_key = normalize_path_key(old_path);
        let is_current = self
            .current_video_path
            .as_ref()
            .map(|p| normalize_path_key(p) == old_key)
            .unwrap_or(false);
        let was_playing = is_current && self.player.is_playing();
        let saved_ms = if is_current {
            self.player.time_ms()
        } else {
            0
        };

        // Release all Windows file handles (VLC + preview worker) before renaming
        self.preview_manager.release_video(Some(old_path));
        if is_current {
            self.flush_current_progress();
            self.player.release_media();
        }

        let new_path = match safe_rename_file(
            old_path,
            &validated_name,
            ext,
            Some(&mut self.file_scope),
            false,
            false,
        ) {
            Ok(p) => p,
            Err(e) => {
                self.modals
                    .open_message("Không thể đổi tên tệp", sanitize_for_log(&e.to_string()));
                if is_current {
                    self.restore_active_playback(old_path, was_playing, saved_ms);
                }
                return;
            }
        };

        relocate_thumbnail(old_path, &new_path, &self.config.thumb_cache_dir);
        let new_key = normalize_path_key(&new_path);
        if let Some(tex) = self.thumb_textures.remove(&old_key) {
            self.thumb_textures.insert(new_key, tex);
        }
        invalidate_metadata_cache(Some(old_path));
        self.history.rename_video(old_path, &new_path);
        self.playlist.rename_video(old_path, &new_path);
        for it in &mut self.library_items {
            if it.norm_key == old_key {
                it.path = new_path.clone();
                it.norm_key = normalize_path_key(&new_path);
                it.display_name = clean_movie_title(&new_path);
            }
        }

        if is_current {
            self.current_video_path = Some(new_path.clone());
            self.playlist.select_episode(&new_path);
            self.restore_active_playback(&new_path, was_playing, saved_ms);
        }
        ctx.request_repaint();
    }

    fn execute_remove_from_playlist(&mut self, ctx: &Context, target_path: &Path) {
        let target_key = normalize_path_key(target_path);
        let is_current = self
            .current_video_path
            .as_ref()
            .map(|p| normalize_path_key(p) == target_key)
            .unwrap_or(false);
        let next_cand = self.playlist.remove_video(target_path);
        if is_current {
            self.handle_active_video_removed(ctx, next_cand);
        }
    }

    fn execute_delete_from_disk(
        &mut self,
        ctx: &Context,
        target_path: &Path,
        use_recycle_bin: bool,
    ) {
        let target_key = normalize_path_key(target_path);
        let is_current = self
            .current_video_path
            .as_ref()
            .map(|p| normalize_path_key(p) == target_key)
            .unwrap_or(false);
        let was_playing = is_current && self.player.is_playing();
        let saved_ms = if is_current {
            self.player.time_ms()
        } else {
            0
        };

        self.preview_manager.release_video(Some(target_path));
        if is_current {
            self.player.release_media();
        }

        match safe_delete_file(
            target_path,
            Some(&self.file_scope),
            use_recycle_bin,
            false,
        ) {
            Ok(_) => {}
            Err(e) if use_recycle_bin && e.code == ErrorCode::RecycleFailed => {
                if is_current {
                    self.restore_active_playback(target_path, was_playing, saved_ms);
                }
                self.modals
                    .open_delete_confirm(target_path, Some(sanitize_for_log(&e.to_string())));
                return;
            }
            Err(e) => {
                self.modals
                    .open_message("Không thể xóa tệp", sanitize_for_log(&e.to_string()));
                if is_current && e.code != ErrorCode::NotFound {
                    self.restore_active_playback(target_path, was_playing, saved_ms);
                }
                return;
            }
        }

        invalidate_metadata_cache(Some(target_path));
        invalidate_thumbnail(target_path, &self.config.thumb_cache_dir);
        self.thumb_textures.remove(&target_key);
        self.history.delete_video(target_path);
        self.library_items.retain(|it| it.norm_key != target_key);
        let next_cand = self.playlist.remove_video(target_path);
        if is_current {
            self.handle_active_video_removed(ctx, next_cand);
        }
    }

    fn restore_active_playback(&mut self, path: &Path, was_playing: bool, saved_ms: i64) {
        if !path.is_file() {
            return;
        }
        if self.player.load_media(path).is_ok() {
            if was_playing {
                self.player.play();
            } else {
                self.player.pause();
            }
            if saved_ms > 0 {
                self.pending_resume_ms = Some(saved_ms);
            }
        }
    }

    fn handle_active_video_removed(&mut self, ctx: &Context, next_candidate: Option<PathBuf>) {
        self.player.release_media();
        self.current_video_path = None;
        self.video_texture = None;
        if let Some(next) = next_candidate.filter(|p| p.is_file()) {
            self.play_video_file(ctx, &next);
        } else {
            self.playlist.clear_selection();
        }
    }

    // -------------------- PLAYBACK & VIEW CONTROLS --------------------

    fn play_prev(&mut self, ctx: &Context) {
        if let Some(prev) = self.playlist.prev_episode() {
            self.play_video_file(ctx, &prev);
        }
    }

    fn play_next(&mut self, ctx: &Context) {
        if let Some(next) = self.playlist.next_episode() {
            self.play_video_file(ctx, &next);
        }
    }

    fn seek_relative(&mut self, delta_secs: f64, window_focused: bool) {
        self.player.seek_relative_secs(delta_secs);
        let sign = if delta_secs >= 0.0 { "+" } else { "" };
        self.osd_toast.show(
            if delta_secs >= 0.0 {
                Icon::Forward
            } else {
                Icon::Backward
            },
            format!("Tua {sign}{} giây", delta_secs.round() as i64),
        );
        if self.is_popout_open {
            self.popout_overlay.show_from_explicit_action(true);
        } else {
            self.main_overlay.show_from_explicit_action(window_focused);
        }
    }

    fn toggle_play_with_osd(&mut self) {
        let now_playing = self.player.toggle_play();
        if !now_playing {
            self.flush_current_progress();
        }
        self.osd_toast.show(
            if now_playing { Icon::Play } else { Icon::Pause },
            if now_playing { "Đang phát" } else { "Tạm dừng" },
        );
    }

    fn cycle_speed(&mut self) {
        const SPEEDS: [f32; 6] = [0.75, 1.0, 1.25, 1.5, 1.75, 2.0];
        let cur = self.player.rate();
        let next = SPEEDS
            .iter()
            .copied()
            .find(|&s| s > cur + 0.05)
            .unwrap_or(SPEEDS[0]);
        self.player.set_rate(next);
        self.osd_toast
            .show(Icon::Sparkles, format!("Tốc độ: {:.2}x", next));
    }

    fn cycle_subtitle(&mut self) {
        if self.cached_sub_tracks.is_empty() {
            self.osd_toast
                .show(Icon::ChatBubble, "Không có kênh phụ đề");
            return;
        }
        let cur = self.player.current_subtitle_track();
        let ids: Vec<i32> = self.cached_sub_tracks.iter().map(|t| t.id).collect();
        let next_idx = match ids.iter().position(|&id| id == cur) {
            Some(i) if i + 1 < ids.len() => Some(i + 1),
            Some(_) => None, // wrap to Off (-1)
            None => Some(0),
        };
        if let Some(idx) = next_idx {
            let track = &self.cached_sub_tracks[idx];
            self.player.set_subtitle_track(track.id);
            self.osd_toast
                .show(Icon::ChatBubble, format!("Phụ đề: {}", track.name));
        } else {
            self.player.set_subtitle_track(-1);
            self.osd_toast.show(Icon::ChatBubble, "Phụ đề: Tắt");
        }
    }

    fn toggle_fit_mode(&mut self) {
        self.video_fit_mode = match self.video_fit_mode {
            VideoFitMode::Fit => VideoFitMode::Fill,
            VideoFitMode::Fill => VideoFitMode::Fit,
        };
        let label = match self.video_fit_mode {
            VideoFitMode::Fit => "Khung hình: Vừa khung (Fit)",
            VideoFitMode::Fill => "Khung hình: Lấp đầy (Fill)",
        };
        self.osd_toast.show(Icon::ArrowsPointingOut, label);
    }

    fn toggle_loop(&mut self) {
        self.is_looping = !self.is_looping;
        self.osd_toast.show(
            Icon::ArrowPath,
            if self.is_looping {
                "Lặp lại tập: Bật"
            } else {
                "Lặp lại tập: Tắt"
            },
        );
    }

    fn capture_screenshot(&mut self) {
        let Some(snap) = self.player.latest_frame_snapshot() else {
            self.osd_toast
                .show(Icon::InformationCircle, "Chưa có khung hình để chụp");
            return;
        };
        let title = self
            .current_video_path
            .as_ref()
            .map(|p| clean_movie_title(p))
            .unwrap_or_else(|| "Video".to_string());
        match save_clean_screenshot(
            &snap.rgba,
            snap.width,
            snap.height,
            &title,
            &self.config.base_dir,
            &self.config.user_data_dir,
        ) {
            Ok(path) => {
                self.osd_toast.show_for(
                    Icon::Sparkles,
                    format!("Đã lưu ảnh: {}", path.display()),
                    2.6,
                );
            }
            Err(e) => {
                self.osd_toast
                    .show(Icon::InformationCircle, format!("Lỗi chụp ảnh: {e}"));
            }
        }
    }

    fn enter_fullscreen(&mut self, ctx: &Context) {
        self.fullscreen_keep_player_ui = false;
        if self.fullscreen.is_active() {
            return;
        }
        if self.is_popout_open {
            self.is_popout_open = false;
        }
        self.view = ActiveView::Player;
        self.controls_state.close_popups();
        self.fullscreen.enter(ctx, self.hwnd);
        self.main_overlay.show_from_explicit_action(true);
    }

    fn enter_player_fullscreen(&mut self, ctx: &Context) {
        self.fullscreen_keep_player_ui = true;
        self.is_playlist_visible = true;
        if self.is_popout_open {
            self.is_popout_open = false;
        }
        self.view = ActiveView::Player;
        self.controls_state.close_popups();
        if !self.fullscreen.is_active() {
            self.fullscreen.enter(ctx, self.hwnd);
        }
        self.main_overlay.hide_immediately(false);
    }

    fn exit_fullscreen(&mut self, ctx: &Context) {
        self.fullscreen_keep_player_ui = false;
        if !self.fullscreen.is_active() {
            return;
        }
        self.fullscreen.exit(ctx, self.hwnd);
        self.main_overlay.hide_immediately(false);
    }

    fn toggle_fullscreen(&mut self, ctx: &Context) {
        if self.fullscreen.is_active() && !self.fullscreen_keep_player_ui {
            self.exit_fullscreen(ctx);
        } else {
            self.enter_fullscreen(ctx);
        }
    }

    fn toggle_player_fullscreen(&mut self, ctx: &Context) {
        if self.fullscreen.is_active() && self.fullscreen_keep_player_ui {
            self.exit_fullscreen(ctx);
        } else {
            self.enter_player_fullscreen(ctx);
        }
    }

    fn open_popout(&mut self, ctx: &Context) {
        if self.fullscreen.is_active() {
            self.exit_fullscreen(ctx);
        }
        self.main_overlay.hide_immediately(false);
        self.controls_state.close_popups();
        self.is_popout_open = true;
    }

    fn restore_from_popout(&mut self, ctx: &Context) {
        self.is_popout_open = false;
        self.popout_overlay.hide_immediately(false);
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    // -------------------- KEYBOARD SHORTCUTS (4.7) --------------------

    fn handle_shortcuts(&mut self, ctx: &Context, window_focused: bool) {
        if self.modals.any_open() || self.updater.modal_open || ctx.wants_keyboard_input() {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::F1)) {
            if self.settings_modal.open && self.settings_modal.active_tab == 1 {
                self.settings_modal.open = false;
            } else {
                self.settings_modal.open = true;
                self.settings_modal.active_tab = 1;
            }
            return;
        }
        if self.settings_modal.open {
            return;
        }
        let in_player = self.view == ActiveView::Player || self.fullscreen.is_active();

        enum KeyCmd {
            TogglePlay,
            Seek(f64),
            SeekPct(f32),
            Vol(i32),
            Mute,
            ToggleFs,
            TogglePlayerFs,
            ExitFs,
            Prev,
            Next,
            TogglePlaylist,
            OpenFolder,
            OpenFile,
            Speed(f32),
            SubDelay(i64),
            CycleSub,
            ToggleFit,
            ToggleLoop,
            Screenshot,
        }

        let mut cmd = None;
        ctx.input(|i| {
            let ctrl = i.modifiers.ctrl || i.modifiers.command;
            if ctrl && i.key_pressed(Key::O) {
                cmd = Some(KeyCmd::OpenFolder);
            } else if ctrl && i.key_pressed(Key::ArrowLeft) {
                cmd = Some(KeyCmd::Prev);
            } else if ctrl && i.key_pressed(Key::ArrowRight) {
                cmd = Some(KeyCmd::Next);
            } else if !ctrl {
                if i.key_pressed(Key::Space) {
                    cmd = Some(KeyCmd::TogglePlay);
                } else if i.key_pressed(Key::ArrowLeft) {
                    cmd = Some(KeyCmd::Seek(-5.0));
                } else if i.key_pressed(Key::ArrowRight) {
                    cmd = Some(KeyCmd::Seek(5.0));
                } else if i.key_pressed(Key::J) {
                    cmd = Some(KeyCmd::Seek(-10.0));
                } else if i.key_pressed(Key::L) {
                    cmd = Some(KeyCmd::Seek(10.0));
                } else if i.key_pressed(Key::ArrowUp) {
                    cmd = Some(KeyCmd::Vol(5));
                } else if i.key_pressed(Key::ArrowDown) {
                    cmd = Some(KeyCmd::Vol(-5));
                } else if i.key_pressed(Key::M) {
                    cmd = Some(KeyCmd::Mute);
                } else if i.modifiers.shift && i.key_pressed(Key::F) {
                    cmd = Some(KeyCmd::TogglePlayerFs);
                } else if i.key_pressed(Key::F) || i.key_pressed(Key::F11) {
                    cmd = Some(KeyCmd::ToggleFs);
                } else if i.key_pressed(Key::Escape) {
                    cmd = Some(KeyCmd::ExitFs);
                } else if i.key_pressed(Key::P) {
                    cmd = Some(KeyCmd::Prev);
                } else if i.key_pressed(Key::N) {
                    cmd = Some(KeyCmd::Next);
                } else if i.key_pressed(Key::B) {
                    cmd = Some(KeyCmd::TogglePlaylist);
                } else if i.key_pressed(Key::O) {
                    cmd = Some(KeyCmd::OpenFile);
                } else if i.key_pressed(Key::OpenBracket) {
                    cmd = Some(KeyCmd::Speed(-0.25));
                } else if i.key_pressed(Key::CloseBracket) {
                    cmd = Some(KeyCmd::Speed(0.25));
                } else if i.key_pressed(Key::G) {
                    cmd = Some(KeyCmd::SubDelay(-100));
                } else if i.key_pressed(Key::H) {
                    cmd = Some(KeyCmd::SubDelay(100));
                } else if i.key_pressed(Key::S) {
                    cmd = Some(KeyCmd::CycleSub);
                } else if i.key_pressed(Key::C) {
                    cmd = Some(KeyCmd::ToggleFit);
                } else if i.key_pressed(Key::R) {
                    cmd = Some(KeyCmd::ToggleLoop);
                } else if i.key_pressed(Key::F12) {
                    cmd = Some(KeyCmd::Screenshot);
                } else {
                    let num_keys = [
                        (Key::Num0, 0.0_f32),
                        (Key::Num1, 0.1),
                        (Key::Num2, 0.2),
                        (Key::Num3, 0.3),
                        (Key::Num4, 0.4),
                        (Key::Num5, 0.5),
                        (Key::Num6, 0.6),
                        (Key::Num7, 0.7),
                        (Key::Num8, 0.8),
                        (Key::Num9, 0.9),
                    ];
                    for (k, pct) in num_keys {
                        if i.key_pressed(k) {
                            cmd = Some(KeyCmd::SeekPct(pct));
                            break;
                        }
                    }
                }
            }
        });

        if let Some(c) = cmd {
            match c {
                KeyCmd::OpenFolder => self.open_folder_dialog(ctx),
                KeyCmd::OpenFile => self.open_file_dialog(ctx),
                _ if !in_player => {}
                KeyCmd::TogglePlay => self.toggle_play_with_osd(),
                KeyCmd::Seek(s) => self.seek_relative(s, window_focused),
                KeyCmd::SeekPct(pct) => {
                    self.player.seek_percentage(pct);
                    self.osd_toast.show(
                        Icon::Forward,
                        format!("Nhảy tới {}%", (pct * 100.0).round() as i32),
                    );
                }
                KeyCmd::Vol(d) => {
                    self.player.change_volume_relative(d);
                    let vol = self.player.volume();
                    self.osd_toast.show(
                        if vol == 0 {
                            Icon::SpeakerXMark
                        } else {
                            Icon::SpeakerWave
                        },
                        format!("Âm lượng: {vol}%"),
                    );
                }
                KeyCmd::Mute => {
                    let muted = self.player.toggle_mute();
                    self.osd_toast.show(
                        if muted {
                            Icon::SpeakerXMark
                        } else {
                            Icon::SpeakerWave
                        },
                        if muted { "Đã tắt tiếng" } else { "Đã mở tiếng" },
                    );
                }
                KeyCmd::ToggleFs => self.toggle_fullscreen(ctx),
                KeyCmd::TogglePlayerFs => self.toggle_player_fullscreen(ctx),
                KeyCmd::ExitFs => self.exit_fullscreen(ctx),
                KeyCmd::Prev => self.play_prev(ctx),
                KeyCmd::Next => self.play_next(ctx),
                KeyCmd::TogglePlaylist => {
                    self.is_playlist_visible = !self.is_playlist_visible;
                    if self.is_playlist_visible {
                        self.playlist_last_active = Instant::now();
                    }
                }
                KeyCmd::Speed(d) => {
                    self.player.adjust_rate(d);
                    self.osd_toast
                        .show(Icon::Sparkles, format!("Tốc độ: {:.2}x", self.player.rate()));
                }
                KeyCmd::SubDelay(delta) => {
                    let next = self.player.subtitle_delay_ms() + delta;
                    self.player.set_subtitle_delay_ms(next);
                    let sign = if next > 0 { "+" } else { "" };
                    self.osd_toast
                        .show(Icon::ChatBubble, format!("Lệch phụ đề: {sign}{next}ms"));
                }
                KeyCmd::CycleSub => self.cycle_subtitle(),
                KeyCmd::ToggleFit => self.toggle_fit_mode(),
                KeyCmd::ToggleLoop => self.toggle_loop(),
                KeyCmd::Screenshot => self.capture_screenshot(),
            }
        }
    }

    /// Poll Windows hardware media keys (Play/Pause, Next, Previous, Stop) from keyboards & Bluetooth headsets.
    fn poll_hardware_media_keys(&mut self, ctx: &Context) {
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
                GetAsyncKeyState, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
                VK_MEDIA_STOP,
            };
            if self.current_video_path.is_none() {
                return;
            }
            let vks = [
                VK_MEDIA_PLAY_PAUSE as i32,
                VK_MEDIA_NEXT_TRACK as i32,
                VK_MEDIA_PREV_TRACK as i32,
                VK_MEDIA_STOP as i32,
            ];
            for (idx, vk) in vks.into_iter().enumerate() {
                let down = unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 };
                let rising = down && !self.media_key_prev_down[idx];
                self.media_key_prev_down[idx] = down;
                if rising {
                    match idx {
                        0 => {
                            if !self.player.toggle_play() {
                                self.flush_current_progress();
                            }
                        }
                        1 => self.play_next(ctx),
                        2 => self.play_prev(ctx),
                        3 => {
                            self.player.pause();
                            self.flush_current_progress();
                        }
                        _ => {}
                    }
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = ctx;
        }
    }

    // -------------------- BACKGROUND POLLING & PROGRESS TICK --------------------

    fn pump_background_events(&mut self, ctx: &Context) {
        self.updater.poll();
        if self.folder_watcher.take_changed() && !self.saved_folders.is_empty() {
            self.rescan_saved_library(ctx);
        }
        // 1. Single-Instance IPC events
        let mut incoming_ipc = Vec::new();
        if let Some(ref rx) = self.ipc_rx {
            while let Ok(ev) = rx.try_recv() {
                incoming_ipc.push(ev);
            }
        }
        for ev in incoming_ipc {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            if let IpcEvent::OpenVideo(path) = ev {
                self.play_single_file(ctx, &path);
            }
        }

        // 2. Completed playlist thumbnails
        while let Some(ev) = self.thumb_worker.poll() {
            let key = normalize_path_key(&ev.video_path);
            if let Some((tex, blur_tex)) = load_thumb_and_backdrop(ctx, &key, &ev.thumb_path) {
                self.thumb_textures.insert(key.clone(), tex);
                self.ambient_backdrop_textures.insert(key, blur_tex);
            }
        }

        // 2b. Completed offline OP/ED audio fingerprint analysis (merges OP + ED, caches BOTH current & sibling!)
        while let Some(seg_ev) = self.segment_worker.poll() {
            let mut merged = self
                .history
                .load_episode_segments(&seg_ev.video_path)
                .map(EpisodeSegments::from_tuple)
                .unwrap_or_default();
            if seg_ev.segments.op_start_ms.is_some() {
                merged.op_start_ms = seg_ev.segments.op_start_ms;
                merged.op_end_ms = seg_ev.segments.op_end_ms;
            }
            if seg_ev.segments.ed_start_ms.is_some() {
                merged.ed_start_ms = seg_ev.segments.ed_start_ms;
                merged.ed_end_ms = seg_ev.segments.ed_end_ms;
            }
            self.history.save_episode_segments(
                &seg_ev.video_path,
                merged.op_start_ms,
                merged.op_end_ms,
                merged.ed_start_ms,
                merged.ed_end_ms,
            );
            if let (Some(sib_p), Some(sib_seg)) = (&seg_ev.sibling_path, &seg_ev.sibling_segments) {
                let mut sib_merged = self
                    .history
                    .load_episode_segments(sib_p)
                    .map(EpisodeSegments::from_tuple)
                    .unwrap_or_default();
                if sib_seg.op_start_ms.is_some() {
                    sib_merged.op_start_ms = sib_seg.op_start_ms;
                    sib_merged.op_end_ms = sib_seg.op_end_ms;
                }
                if sib_seg.ed_start_ms.is_some() {
                    sib_merged.ed_start_ms = sib_seg.ed_start_ms;
                    sib_merged.ed_end_ms = sib_seg.ed_end_ms;
                }
                self.history.save_episode_segments(
                    sib_p,
                    sib_merged.op_start_ms,
                    sib_merged.op_end_ms,
                    sib_merged.ed_start_ms,
                    sib_merged.ed_end_ms,
                );
            }
            if self
                .current_video_path
                .as_ref()
                .is_some_and(|p| normalize_path_key(p) == normalize_path_key(&seg_ev.video_path))
            {
                self.current_segments = merged;
            }
        }

        // 3. Upload latest decoded video frame into GPU texture (+ zero-cost black-thumbnail self-heal)
        if let Some(snap) = self.player.poll_frame(self.last_video_frame_seq) {
            self.last_video_frame_seq = snap.seq;

            if let Some(ref cur_path) = self.current_video_path.clone() {
                if self.player.is_playing() && self.player.time_ms() >= 2_500 {
                    let norm_key = normalize_path_key(cur_path);
                    if !self.healed_thumb_keys.contains(&norm_key) {
                        let needs_heal = !self.thumb_textures.contains_key(&norm_key)
                            || get_cached_thumbnail(cur_path, &self.config.thumb_cache_dir)
                                .is_none_or(|p| is_image_file_mostly_black(&p));
                        if needs_heal {
                            if let Some(saved_thumb) = save_live_frame_thumbnail(
                                cur_path,
                                &self.config.thumb_cache_dir,
                                &snap.rgba,
                                snap.width,
                                snap.height,
                            ) {
                                if let Some((tex, blur_tex)) =
                                    load_thumb_and_backdrop(ctx, &norm_key, &saved_thumb)
                                {
                                    self.thumb_textures.insert(norm_key.clone(), tex);
                                    self.ambient_backdrop_textures
                                        .insert(norm_key.clone(), blur_tex);
                                }
                                self.healed_thumb_keys.insert(norm_key);
                            }
                        } else {
                            self.healed_thumb_keys.insert(norm_key);
                        }
                    }
                }
            }

            let color_img =
                ColorImage::from_rgba_unmultiplied([snap.width, snap.height], &snap.rgba);
            match &mut self.video_texture {
                Some(tex) => tex.set(color_img, TextureOptions::LINEAR),
                None => {
                    self.video_texture = Some(ctx.load_texture(
                        "fmp_live_video",
                        color_img,
                        TextureOptions::LINEAR,
                    ));
                }
            }
            if let Some((vw, vh)) = self.player.video_dimensions() {
                self.video_aspect = vw as f32 / vh.max(1) as f32;
            } else {
                self.video_aspect = snap.width as f32 / snap.height.max(1) as f32;
            }
        }

        // Refresh subtitle/audio tracks & chapter markers periodically while media is loaded
        if self.current_video_path.is_some()
            && (self.last_track_poll.elapsed() >= Duration::from_millis(1500)
                || (self.controls_state.track_menu_open
                    && self.last_track_poll.elapsed() >= Duration::from_millis(400)))
        {
            self.refresh_playback_tracks();
        }

        self.poll_hardware_media_keys(ctx);

        // 4. Deferred resume seek once libVLC enters Playing state & knows media length
        if let Some(resume_ms) = self.pending_resume_ms {
            if self.player.is_playing() && self.player.length_ms() > 0 {
                self.player.set_time_ms(resume_ms);
                self.pending_resume_ms = None;
            }
        }

        // 5. Periodic 350ms playback progress & auto-next-episode check
        if self.last_tick.elapsed() >= Duration::from_millis(350) {
            self.last_tick = Instant::now();
            let state = self.player.state();

            if state == PlayerState::Ended {
                if let Some(cur) = self.current_video_path.clone() {
                    if self.ended_handled_for.as_ref() != Some(&cur) {
                        self.ended_handled_for = Some(cur.clone());
                        let total_ms = self.player.length_ms();
                        if total_ms > 0 {
                            self.history
                                .record_tick(&cur, total_ms as f64 / 1000.0, 100.0);
                        }
                        self.flush_current_progress();
                        if self.is_looping {
                            self.play_video_file(ctx, &cur);
                            self.pending_resume_ms = None;
                        } else {
                            self.play_next(ctx);
                        }
                    }
                }
            } else if self.player.is_playing() {
                if let Some(cur) = self.current_video_path.clone() {
                    let total_ms = self.player.length_ms();
                    let cur_ms = self.player.time_ms();
                    if total_ms > 0 {
                        let cur_sec = cur_ms as f64 / 1000.0;
                        let tot_sec = total_ms as f64 / 1000.0;
                        let pct = ((cur_sec / tot_sec) * 100.0).clamp(0.0, 100.0);
                        self.history.record_tick(&cur, cur_sec, pct);

                        // Enrich matching LibraryVideoItem with live duration & resolution
                        let cur_key = normalize_path_key(&cur);
                        if let Some(item) =
                            self.library_items.iter_mut().find(|it| it.norm_key == cur_key)
                        {
                            if item.duration_ms.is_none() {
                                item.duration_ms = Some(total_ms);
                            }
                            if item.resolution.is_none() {
                                if let Some((vw, vh)) = self.player.video_dimensions() {
                                    let q = if vh >= 2100 || vw >= 3800 {
                                        "4K"
                                    } else if vh >= 1400 || vw >= 2500 {
                                        "1440p"
                                    } else if vh >= 1000 || vw >= 1900 {
                                        "1080p"
                                    } else if vh >= 700 || vw >= 1200 {
                                        "720p"
                                    } else {
                                        "SD"
                                    };
                                    item.resolution = Some(q.to_string());
                                }
                            }
                        }
                    }
                }
                ctx.request_repaint_after(Duration::from_millis(350));
            }
        } else if self.player.is_playing() {
            ctx.request_repaint_after(Duration::from_millis(350));
        }
    }

    fn handle_landing_action(&mut self, ctx: &Context, act: LandingAction) {
        match act {
            LandingAction::OpenFolder => self.open_folder_dialog(ctx),
            LandingAction::OpenFile => self.open_file_dialog(ctx),
            LandingAction::RefreshLibrary => self.rescan_saved_library(ctx),
            LandingAction::RemoveLibraryFolder(dir) => self.remove_library_folder(ctx, &dir),
            LandingAction::PlayVideo(p) => self.play_from_library(ctx, &p),
            LandingAction::ToggleFavorite(p) => {
                let norm = normalize_path_key(&p);
                let now_fav = if self.favorites.contains(&norm) {
                    self.favorites.remove(&norm);
                    false
                } else {
                    self.favorites.insert(norm);
                    true
                };
                self.history.set_favorite(&p, now_fav);
            }
            LandingAction::OpenSettingsModal => {
                self.settings_modal.open = true;
                self.settings_modal.last_cleanup_msg = None;
            }
            LandingAction::OpenScreenshotsFolder => {
                let dir = resolve_screenshot_dir(&self.config.base_dir, &self.config.user_data_dir);
                #[cfg(windows)]
                {
                    let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
                }
            }
            LandingAction::RunHousekeeperNow => {
                let active_thumbs: HashSet<String> = self
                    .library_items
                    .iter()
                    .filter_map(|it| {
                        crate::security::get_safe_thumbnail_path(
                            &it.path,
                            &self.config.thumb_cache_dir,
                        )
                        .ok()
                    })
                    .filter_map(|tp| {
                        tp.file_name()
                            .and_then(|s| s.to_str())
                            .map(|s| s.to_ascii_lowercase())
                    })
                    .collect();
                let mut rep = run_local_cleanup(
                    &std::env::temp_dir(),
                    &self.config.thumb_cache_dir,
                    &active_thumbs,
                    THUMB_MAX_AGE_DAYS,
                    THUMB_MAX_BYTES,
                );
                if let Some(db_ref) = self.history.db_handle() {
                    rep.removed_segments = db_ref
                        .prune_expired_segments(SEGMENTS_MAX_AGE_DAYS)
                        .unwrap_or(0);
                }
                let freed_mb = rep.reclaimed_thumb_bytes as f64 / (1024.0 * 1024.0);
                self.settings_modal.last_cleanup_msg = Some(format!(
                    "Đã dọn xong: {} tệp tạm, {} ảnh cũ ({:.2} MB), {} dấu OP/ED hết hạn.",
                    rep.removed_temp_wavs,
                    rep.removed_thumbs,
                    freed_mb,
                    rep.removed_segments
                ));
            }
            LandingAction::ClearSegmentsCache => {
                let removed = self.history.clear_all_episode_segments();
                self.current_segments = EpisodeSegments::default();
                self.segment_analysis_queued = false;
                self.settings_modal.last_cleanup_msg = Some(format!(
                    "Đã xóa {removed} mục dữ liệu Opening/Ending đã lưu."
                ));
            }
            LandingAction::ToggleAutoDetectSegments(enabled) => {
                self.auto_detect_segments = enabled;
                self.save_user_settings();
            }
            LandingAction::RenameVideo(p) => self.modals.open_rename(&p),
            LandingAction::RemoveFromLibrary(p) => {
                let norm = normalize_path_key(&p);
                self.hidden_library_keys.insert(norm.clone());
                self.history.hide_library_video(&p);
                self.library_items.retain(|it| it.norm_key != norm);
            }
            LandingAction::DeleteVideo(p) => self.modals.open_delete_confirm(&p, None),
            LandingAction::OpenFileLocation(p) => {
                if let Err(e) = open_in_explorer_safely(&p) {
                    self.modals.open_message(
                        "Không tìm thấy tệp",
                        sanitize_for_log(&e.to_string()),
                    );
                }
            }
            LandingAction::ShowProperties(p) => {
                self.modals.properties = Some(PropertiesModal::spawn(
                    p,
                    self.config.vlc_dir.clone(),
                    ctx.clone(),
                ));
            }
            LandingAction::OpenUpdateModal => {
                self.updater.modal_open = true;
                if matches!(self.updater.state, crate::updater::UpdateState::Idle) {
                    let ctx_w = ctx.clone();
                    self.updater.start_check(
                        self.config.mode,
                        Arc::new(move || ctx_w.request_repaint()),
                    );
                }
            }
            LandingAction::CheckForUpdates => {
                let ctx_w = ctx.clone();
                self.updater
                    .start_check(self.config.mode, Arc::new(move || ctx_w.request_repaint()));
            }
            LandingAction::DownloadUpdate(rel) => {
                let ctx_w = ctx.clone();
                self.updater.start_download(
                    rel,
                    self.config.user_data_dir.clone(),
                    Arc::new(move || ctx_w.request_repaint()),
                );
            }
            LandingAction::ApplyUpdate(path) => {
                self.flush_current_progress();
                match apply_downloaded_update(&self.config, &path) {
                    Ok(()) => {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                    Err(e) => {
                        self.modals
                            .open_message("Không thể áp dụng cập nhật", sanitize_for_log(&e));
                    }
                }
            }
            LandingAction::OpenReleasesUrl(url) => open_releases_page(&url),
        }
    }

    fn apply_overlay_action(&mut self, ctx: &Context, act: OverlayAction) {
        match act {
            OverlayAction::TogglePlay => self.toggle_play_with_osd(),
            OverlayAction::PrevEpisode => self.play_prev(ctx),
            OverlayAction::NextEpisode => self.play_next(ctx),
            OverlayAction::SeekRelative(s) => self.seek_relative(s, true),
            OverlayAction::SeekPercentage(p) => self.player.seek_percentage(p),
            OverlayAction::VolumeChanged(v) => {
                self.player.set_volume(v);
                self.osd_toast.show(
                    if v == 0 {
                        Icon::SpeakerXMark
                    } else {
                        Icon::SpeakerWave
                    },
                    format!("Âm lượng: {v}%"),
                );
            }
            OverlayAction::ToggleMute => {
                let muted = self.player.toggle_mute();
                self.osd_toast.show(
                    if muted {
                        Icon::SpeakerXMark
                    } else {
                        Icon::SpeakerWave
                    },
                    if muted { "Đã tắt tiếng" } else { "Đã mở tiếng" },
                );
            }
            OverlayAction::CycleSpeed => self.cycle_speed(),
            OverlayAction::CycleSubtitle => self.cycle_subtitle(),
            OverlayAction::ToggleLoop => self.toggle_loop(),
            OverlayAction::TakeScreenshot => self.capture_screenshot(),
            OverlayAction::EnterFullscreen => self.enter_fullscreen(ctx),
            OverlayAction::ExitFullscreen => self.exit_fullscreen(ctx),
            OverlayAction::SwitchToPlayerFullscreen => self.enter_player_fullscreen(ctx),
            OverlayAction::RestoreFromPopout => self.restore_from_popout(ctx),
        }
    }

    fn show_seek_hover_preview(&mut self, ctx: &Context, hover_ms: i64, pos: egui::Pos2, top_y: f32) {
        let Some(ref cur_path) = self.current_video_path.clone() else {
            return;
        };
        let bucket = PreviewManager::bucket_for_ms(hover_ms);
        let norm_key = normalize_path_key(cur_path);
        let key = (norm_key.clone(), bucket);

        // Discard texture from a different video so we never flash a stale frame
        if self
            .last_preview_key
            .as_ref()
            .is_some_and(|(k, _)| k != &norm_key)
        {
            self.preview_texture = None;
            self.last_preview_key = None;
        }

        let mut exact_ready = self.last_preview_key.as_ref() == Some(&key);
        if let Some(img_arc) = self.preview_manager.get_or_request(cur_path, hover_ms) {
            if !exact_ready {
                self.last_preview_key = Some(key);
                let cloned = (*img_arc).clone();
                match &mut self.preview_texture {
                    Some(tex) => tex.set(cloned, TextureOptions::LINEAR),
                    None => {
                        self.preview_texture = Some(ctx.load_texture(
                            "fmp_seek_preview",
                            cloned,
                            TextureOptions::LINEAR,
                        ));
                    }
                }
                exact_ready = true;
            }
        }
        let tex_to_show = if exact_ready {
            self.preview_texture.as_ref()
        } else {
            None
        };
        let chapter_label = self
            .cached_chapters
            .iter()
            .rfind(|c| hover_ms >= c.start_ms)
            .map(|c| c.name.as_str());
        render_seek_preview_popup(ctx, hover_ms, pos.x, top_y, tex_to_show, chapter_label);
    }

    fn render_active_segment_prompt(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &Context,
        video_rect: egui::Rect,
        current_ms: i64,
        total_ms: i64,
        bottom_clearance: f32,
    ) -> bool {
        if self.modals.any_open() || self.settings_modal.open || self.current_video_path.is_none() {
            return false;
        }
        let next_ep = self.playlist.next_episode();
        let prompt = self
            .current_segments
            .active_prompt(current_ms, total_ms, next_ep.is_some());
        if prompt == SegmentPrompt::None {
            return false;
        }
        let cur_key = self
            .current_video_path
            .as_ref()
            .map(|p| normalize_path_key(p));
        let is_next_card = matches!(
            prompt,
            SegmentPrompt::NextEpisodeAtEnding | SegmentPrompt::NextEpisodeNearEnd
        );
        if is_next_card && self.next_prompt_dismissed_for == cur_key {
            return false;
        }

        let next_title = next_ep.as_ref().map(|p| clean_movie_title(p));
        let next_thumb = next_ep
            .as_ref()
            .and_then(|p| self.thumb_textures.get(&normalize_path_key(p)));

        if let Some(act) = render_segment_prompt(
            ui,
            video_rect,
            prompt,
            next_title.as_deref(),
            next_thumb,
            bottom_clearance,
        ) {
            match act {
                SegmentPromptAction::SkipToMs(target) => {
                    self.player.set_time_ms(target);
                }
                SegmentPromptAction::PlayNextEpisode => {
                    self.play_next(ctx);
                }
                SegmentPromptAction::Dismiss => {
                    self.next_prompt_dismissed_for = cur_key;
                }
            }
            return true;
        }
        false
    }
}

impl eframe::App for FluentPlayerApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if self.fullscreen.is_active() {
            [0.0, 0.0, 0.0, 1.0]
        } else {
            egui::Rgba::from(COLOR_BG_APP).to_array()
        }
    }

    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        if !self.win32_polished {
            self.hwnd = extract_hwnd(frame);
            if let Some(h) = self.hwnd {
                apply_win32_window_polish(h, &self.config.logo_ico_path());
                self.win32_polished = true;
            }
        }
        self.fullscreen.sync(ctx, self.hwnd);

        // Check foreground/focus state cleanly on Windows for Alt+Tab overlay safety
        let egui_focused = ctx.input(|i| i.focused);
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        let window_focused = egui_focused && !minimized && is_hwnd_foreground(self.hwnd);

        if !window_focused {
            self.controls_state.close_popups();
        }

        self.pump_background_events(ctx);

        // Drag-and-drop files or directories onto any page
        let is_hovering_drop = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let dropped_paths: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|df| df.path.clone())
                .collect()
        });
        if let Some(first_drop) = dropped_paths.first() {
            self.handle_dropped_path(ctx, first_drop);
        }

        self.handle_shortcuts(ctx, window_focused);

        let cur_title = self
            .current_video_path
            .as_ref()
            .map(|p| clean_movie_title(p))
            .unwrap_or_else(|| "Chưa phát video".to_string());
        let is_playing = self.player.is_playing();
        let current_ms = self.player.time_ms();
        let total_ms = self.player.length_ms();
        let volume = self.player.volume();
        let is_muted = self.player.is_muted();
        let speed = self.player.rate();
        let active_sub_id = self.player.current_subtitle_track();
        let has_active_sub = active_sub_id >= 0;
        let chapter_pcts: Vec<f32> = if total_ms > 0 {
            self.cached_chapters
                .iter()
                .map(|c| (c.start_ms as f32 / total_ms as f32).clamp(0.0, 1.0))
                .collect()
        } else {
            Vec::new()
        };

        // Keep Windows display awake while actively playing video
        let keep_awake = is_playing && (self.view == ActiveView::Player || self.fullscreen.is_active());
        if keep_awake != self.keep_awake_active {
            set_display_keep_awake(keep_awake);
            self.keep_awake_active = keep_awake;
        }

        let any_modal_open = self.modals.any_open() || self.settings_modal.open || self.updater.modal_open;
        let mut pending_hover_preview: Option<(i64, egui::Pos2, f32)> = None;

        if self.fullscreen.is_active() && !self.fullscreen_keep_player_ui {
            // ---------------- VIDEO FULLSCREEN VIEW (Pure Cinema + Auto-Hiding HUD) ----------------
            CentralPanel::default()
                .frame(egui::Frame::NONE.fill(Color32::BLACK))
                .show(ctx, |ui| {
                    let full_rect = ctx.screen_rect();
                    ui.set_clip_rect(full_rect);
                    let resp = ui.allocate_rect(full_rect, Sense::click());

                    draw_video_with_fit_mode(
                        ui,
                        full_rect,
                        self.video_texture.as_ref(),
                        self.video_aspect,
                        self.video_fit_mode,
                    );

                    let wheel = ui.input(|i| i.smooth_scroll_delta.y);
                    if wheel.abs() > 0.5 && !any_modal_open {
                        self.player
                            .change_volume_relative(if wheel > 0.0 { 5 } else { -5 });
                        let vol = self.player.volume();
                        self.osd_toast.show(
                            if vol == 0 {
                                Icon::SpeakerXMark
                            } else {
                                Icon::SpeakerWave
                            },
                            format!("Âm lượng: {vol}%"),
                        );
                    }

                    self.main_overlay.update_frame(
                        ctx,
                        window_focused && !any_modal_open,
                        full_rect,
                        OverlayMode::Fullscreen,
                    );
                    let (ov_act, ov_hover) = self.main_overlay.render_on_video(
                        ui,
                        full_rect,
                        OverlayMode::Fullscreen,
                        &cur_title,
                        is_playing,
                        current_ms,
                        total_ms,
                        volume,
                        is_muted,
                        speed,
                        has_active_sub,
                        self.is_looping,
                        &chapter_pcts,
                    );
                    let ov_clicked = ov_act.is_some();
                    if let Some(a) = ov_act {
                        self.apply_overlay_action(ctx, a);
                    }
                    if ov_hover.is_some() {
                        pending_hover_preview = ov_hover;
                    }
                    let fs_clearance = if self.main_overlay.is_visible() { 104.0 } else { 26.0 };
                    let prompt_clicked = self.render_active_segment_prompt(
                        ui,
                        ctx,
                        full_rect,
                        current_ms,
                        total_ms,
                        fs_clearance,
                    );
                    if resp.clicked() && !any_modal_open && !ov_clicked && !prompt_clicked {
                        self.toggle_play_with_osd();
                    }
                    if resp.double_clicked() && !any_modal_open && !ov_clicked && !prompt_clicked {
                        self.exit_fullscreen(ctx);
                    }
                    self.osd_toast.render(ui, full_rect);
                });
        } else {
            match self.view {
                ActiveView::Landing => {
                    let recent = self.history.recent_existing_videos(3);
                    let mut land_act = None;
                    let active_backdrop = self
                        .library_items
                        .iter()
                        .filter(|it| self.ambient_backdrop_textures.contains_key(&it.norm_key))
                        .nth(self.library_view.slide_index)
                        .or_else(|| {
                            self.library_items
                                .iter()
                                .find(|it| self.ambient_backdrop_textures.contains_key(&it.norm_key))
                        })
                        .and_then(|it| self.ambient_backdrop_textures.get(&it.norm_key));

                    CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            land_act = render_library_home(
                                ui,
                                &mut self.library_view,
                                self.logo_texture.as_ref(),
                                active_backdrop,
                                &self.saved_folders,
                                &self.library_items,
                                &self.history,
                                &self.favorites,
                                &self.thumb_textures,
                                &recent,
                                &self.updater,
                                is_hovering_drop,
                                self.config.storage_warning.as_deref(),
                            );
                        });

                    if let Some(act) = land_act {
                        self.handle_landing_action(ctx, act);
                    }
                }
                ActiveView::Player => {
                    let mut sidebar_action = None;
                    let mut controls_action = None;
                    let mut overlay_action = None;
                    let mut popout_restore_btn = false;
                    let mut toggle_play_click = false;
                    let mut toggle_fs_dbl = false;
                    let mut nav_home = false;
                    let mut nav_switch_folder = false;

                    CentralPanel::default()
                        .frame(
                            egui::Frame::NONE
                                .fill(COLOR_BG_APP)
                                .inner_margin(egui::Margin::symmetric(14, 12)),
                        )
                        .show(ctx, |ui| {
                            // Smooth slide & fade + 10-second idle auto-compact for the right-side Playlist Sidebar
                            const SIDEBAR_IDLE_SECS: f32 = 10.0;
                            const SIDEBAR_IDLE_COMPACT_W: f32 = 260.0;

                            let slide_t = ctx.animate_bool_with_time(
                                egui::Id::new("fmp_playlist_sidebar_anim"),
                                self.is_playlist_visible,
                                0.22,
                            );
                            if slide_t > 0.005 {
                                let ease = slide_t * slide_t * (3.0 - 2.0 * slide_t);
                                let fully_open = self.is_playlist_visible && slide_t >= 0.995;
                                let user_w = self.playlist_width.clamp(248.0, 420.0);

                                // Auto-compact ONLY after 10 seconds of zero interaction with the sidebar
                                let idle_elapsed = self.playlist_last_active.elapsed().as_secs_f32();
                                let can_auto_compact = fully_open
                                    && is_playing
                                    && user_w > SIDEBAR_IDLE_COMPACT_W + 6.0
                                    && !ctx.wants_keyboard_input()
                                    && self.playlist.search_query().is_empty();
                                let is_idle_compact =
                                    can_auto_compact && idle_elapsed >= SIDEBAR_IDLE_SECS;
                                if can_auto_compact && !is_idle_compact {
                                    let wait_secs = (SIDEBAR_IDLE_SECS - idle_elapsed).max(0.05);
                                    ctx.request_repaint_after(Duration::from_secs_f32(wait_secs));
                                }

                                let idle_t = ctx.animate_bool_with_time(
                                    egui::Id::new("fmp_playlist_idle_compact_anim"),
                                    is_idle_compact,
                                    0.32,
                                );
                                let idle_ease = idle_t * idle_t * (3.0 - 2.0 * idle_t);
                                let effective_w =
                                    user_w + (SIDEBAR_IDLE_COMPACT_W - user_w) * idle_ease;
                                let anim_w = (effective_w * ease).max(1.0);
                                let left_margin = (12.0 * ease).round() as i8;
                                let allow_user_resize = fully_open && idle_t <= 0.005;

                                let mut panel = egui::SidePanel::right("fmp_right_playlist_panel")
                                    .frame(
                                        egui::Frame::NONE
                                            .fill(COLOR_BG_APP)
                                            .inner_margin(egui::Margin {
                                                left: left_margin,
                                                right: 0,
                                                top: 0,
                                                bottom: 0,
                                            }),
                                    );
                                panel = if allow_user_resize {
                                    panel
                                        .resizable(true)
                                        .default_width(user_w)
                                        .width_range(248.0..=420.0)
                                } else {
                                    panel.resizable(false).exact_width(anim_w)
                                };

                                let panel_resp = panel.show_inside(ui, |ui| {
                                    let clip = ui.max_rect();
                                    ui.set_clip_rect(clip);
                                    if !fully_open {
                                        ui.multiply_opacity(ease);
                                    }
                                    let prev_grp = self.playlist.current_group().to_string();
                                    let mut child_ui = if fully_open {
                                        None
                                    } else {
                                        Some(ui.new_child(egui::UiBuilder::new().max_rect(
                                            egui::Rect::from_min_size(
                                                clip.min,
                                                vec2((effective_w - 12.0).max(180.0), clip.height()),
                                            ),
                                        )))
                                    };
                                    let draw_ui = child_ui.as_mut().unwrap_or(ui);
                                    sidebar_action = render_playlist_sidebar(
                                        draw_ui,
                                        &mut self.playlist,
                                        &self.history,
                                        &self.thumb_textures,
                                        &mut self.playlist_density,
                                    );
                                    if self.playlist.current_group() != prev_grp {
                                        self.playlist_last_active = Instant::now();
                                        self.queue_missing_thumbnails_for_current_group(ctx);
                                    }
                                });

                                // Detect any pointer hover / click / drag inside sidebar (including its resize divider)
                                let ptr_in_sidebar = ctx.input(|i| {
                                    i.pointer.latest_pos().is_some_and(|p| {
                                        panel_resp.response.rect.expand2(vec2(10.0, 0.0)).contains(p)
                                    })
                                });
                                let ptr_dragging = ctx.input(|i| i.pointer.any_down());
                                if ptr_in_sidebar || sidebar_action.is_some() {
                                    self.playlist_last_active = Instant::now();
                                }
                                // Only persist width when the user actively drags the resize divider
                                if allow_user_resize && ptr_dragging && ptr_in_sidebar {
                                    self.playlist_width =
                                        panel_resp.response.rect.width().clamp(248.0, 420.0);
                                }
                            }

                            CentralPanel::default()
                                .frame(egui::Frame::NONE.fill(COLOR_BG_APP))
                                .show_inside(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 10.0;

                                    // Top Navigation Bar (Sleek Pill Home, Folder Path, Switch Folder, Playlist Toggle, Exit Player Fullscreen)
                                    let mut toggle_pl_top = false;
                                    let mut exit_player_fs_top = false;
                                    let in_player_fs =
                                        self.fullscreen.is_active() && self.fullscreen_keep_player_ui;
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        let nav_pill_style = IconButtonStyle {
                                            fill: Color32::from_rgb(0x18, 0x18, 0x1B),
                                            hover_fill: Color32::from_rgb(0x23, 0x23, 0x28),
                                            stroke: egui::Stroke::new(0.75_f32, border_subtle()),
                                            fg: COLOR_TEXT_PRIMARY,
                                            font_px: 12.5,
                                            icon_px: 15.0,
                                            radius: 16,
                                        };
                                        let r_home = icon_text_button(
                                            ui,
                                            Icon::Home,
                                            "Trang chủ",
                                            vec2(106.0, 32.0),
                                            nav_pill_style,
                                        )
                                        .on_hover_text("Quay lại Thư viện phim");
                                        if r_home.clicked() {
                                            nav_home = true;
                                        }

                                        let ep_count = self.playlist.total_in_current_group();
                                        let pl_label = format!("Danh sách ({ep_count})");
                                        let pl_w = 128.0;
                                        let switch_w = 124.0;
                                        let fs_exit_w = if in_player_fs { 132.0 } else { 0.0 };
                                        let path_max_w = (ui.available_width()
                                            - switch_w
                                            - pl_w
                                            - fs_exit_w
                                            - 36.0)
                                            .max(40.0);
                                        egui::Frame::NONE
                                            .fill(Color32::from_rgb(0x15, 0x15, 0x18))
                                            .stroke(egui::Stroke::new(0.75_f32, border_subtle()))
                                            .corner_radius(egui::CornerRadius::same(16))
                                            .inner_margin(egui::Margin::symmetric(12, 6))
                                            .show(ui, |ui| {
                                                ui.set_max_width(path_max_w);
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 6.0;
                                                    ui.add(Icon::Folder.image(
                                                        13.5,
                                                        Color32::from_rgb(0x88, 0x88, 0x90),
                                                    ));
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(&self.folder_label)
                                                                .size(12.0)
                                                                .color(Color32::from_rgb(
                                                                    0xB6, 0xB6, 0xBE,
                                                                )),
                                                        )
                                                        .truncate(),
                                                    )
                                                    .on_hover_text(&self.folder_label);
                                                });
                                            });

                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.spacing_mut().item_spacing.x = 8.0;
                                                if in_player_fs
                                                    && icon_text_button(
                                                        ui,
                                                        Icon::ArrowsPointingIn,
                                                        "Thu nhỏ (Esc)",
                                                        vec2(fs_exit_w, 32.0),
                                                        nav_pill_style,
                                                    )
                                                    .on_hover_text("Thoát toàn màn hình trình phát (Esc)")
                                                    .clicked()
                                                {
                                                    exit_player_fs_top = true;
                                                }
                                                let pl_style = if self.is_playlist_visible {
                                                    IconButtonStyle {
                                                        fill: Color32::from_rgba_unmultiplied(0, 120, 212, 48),
                                                        hover_fill: Color32::from_rgba_unmultiplied(0, 120, 212, 76),
                                                        stroke: egui::Stroke::new(
                                                            0.75_f32,
                                                            Color32::from_rgba_unmultiplied(0, 120, 212, 160),
                                                        ),
                                                        fg: Color32::WHITE,
                                                        font_px: 12.0,
                                                        icon_px: 14.5,
                                                        radius: 16,
                                                    }
                                                } else {
                                                    nav_pill_style
                                                };
                                                if icon_text_button(
                                                    ui,
                                                    Icon::QueueList,
                                                    &pl_label,
                                                    vec2(pl_w, 32.0),
                                                    pl_style,
                                                )
                                                .on_hover_text("Ẩn/Hiện danh sách tập (Phím B)")
                                                .clicked()
                                                {
                                                    toggle_pl_top = true;
                                                }

                                                let r_sw = icon_text_button(
                                                    ui,
                                                    Icon::FolderOpen,
                                                    "Đổi thư mục",
                                                    vec2(switch_w, 32.0),
                                                    nav_pill_style,
                                                );
                                                if r_sw.clicked() {
                                                    nav_switch_folder = true;
                                                }
                                            },
                                        );
                                    });
                                    if toggle_pl_top {
                                        self.is_playlist_visible = !self.is_playlist_visible;
                                        if self.is_playlist_visible {
                                            self.playlist_last_active = Instant::now();
                                        }
                                    }
                                    if exit_player_fs_top {
                                        self.exit_fullscreen(ctx);
                                    }

                                    // Reserve bottom height for 3-row Minimalist PlayerControlsBar (`108 px`)
                                    let controls_h = 108.0f32;
                                    let video_h =
                                        (ui.available_height() - controls_h - 10.0).max(220.0);
                                    let video_size = vec2(ui.available_width(), video_h);

                                    if self.is_popout_open {
                                        ui.allocate_ui_with_layout(
                                            video_size,
                                            Layout::top_down(Align::Center),
                                            |ui| {
                                                if render_popout_placeholder(ui) {
                                                    popout_restore_btn = true;
                                                }
                                            },
                                        );
                                    } else {
                                        let (video_rect, v_resp) =
                                            ui.allocate_exact_size(video_size, Sense::click());
                                        // Cinema stage container with subtle hairline border
                                        ui.painter().rect_filled(
                                            video_rect,
                                            egui::CornerRadius::same(14),
                                            Color32::BLACK,
                                        );
                                        draw_video_with_fit_mode(
                                            ui,
                                            video_rect.shrink(1.0),
                                            self.video_texture.as_ref(),
                                            self.video_aspect,
                                            self.video_fit_mode,
                                        );
                                        ui.painter().rect_stroke(
                                            video_rect,
                                            egui::CornerRadius::same(14),
                                            egui::Stroke::new(0.75_f32, border_subtle()),
                                            egui::StrokeKind::Inside,
                                        );

                                        // Scroll wheel over video adjusts volume cleanly
                                        if v_resp.hovered() && !any_modal_open {
                                            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
                                            if wheel.abs() > 0.5 {
                                                self.player.change_volume_relative(if wheel > 0.0 {
                                                    5
                                                } else {
                                                    -5
                                                });
                                                let vol = self.player.volume();
                                                self.osd_toast.show(
                                                    if vol == 0 {
                                                        Icon::SpeakerXMark
                                                    } else {
                                                        Icon::SpeakerWave
                                                    },
                                                    format!("Âm lượng: {vol}%"),
                                                );
                                            }
                                        }

                                        let allow_hover = self.main_overlay.update_frame(
                                            ctx,
                                            window_focused && !any_modal_open,
                                            video_rect,
                                            OverlayMode::Main,
                                        );
                                        let (ov_act, _) = self.main_overlay.render_on_video(
                                            ui,
                                            video_rect,
                                            OverlayMode::Main,
                                            &cur_title,
                                            is_playing,
                                            current_ms,
                                            total_ms,
                                            volume,
                                            is_muted,
                                            speed,
                                            has_active_sub,
                                            self.is_looping,
                                            &chapter_pcts,
                                        );
                                        let ov_clicked = ov_act.is_some();
                                        overlay_action = ov_act;
                                        let _ = allow_hover;
                                        let prompt_clicked = self.render_active_segment_prompt(
                                            ui,
                                            ctx,
                                            video_rect,
                                            current_ms,
                                            total_ms,
                                            18.0,
                                        );
                                        if v_resp.clicked() && !any_modal_open && !ov_clicked && !prompt_clicked {
                                            toggle_play_click = true;
                                        }
                                        if v_resp.double_clicked() && !any_modal_open && !ov_clicked && !prompt_clicked {
                                            toggle_fs_dbl = true;
                                        }
                                        self.osd_toast.render(ui, video_rect);
                                    }

                                    // Bottom Controls Bar
                                    let allow_bar_popups =
                                        window_focused && !any_modal_open;
                                    let active_aud_id = self.player.current_audio_track();
                                    let sub_delay_ms = self.player.subtitle_delay_ms();
                                    let ctrl_res = self.controls_state.render(
                                        ui,
                                        &ControlsBarProps {
                                            title: &cur_title,
                                            is_playing,
                                            current_ms,
                                            total_ms,
                                            volume,
                                            is_muted,
                                            speed,
                                            is_playlist_visible: self.is_playlist_visible,
                                            allow_hover_popups: allow_bar_popups,
                                            subtitle_tracks: &self.cached_sub_tracks,
                                            active_subtitle_id: active_sub_id,
                                            audio_tracks: &self.cached_audio_tracks,
                                            active_audio_id: active_aud_id,
                                            subtitle_delay_ms: sub_delay_ms,
                                            chapter_pcts: &chapter_pcts,
                                        },
                                    );
                                    controls_action = ctrl_res.action;
                                    if ctrl_res.hover_seek_ms.is_some() {
                                        pending_hover_preview = ctrl_res.hover_seek_ms;
                                    }
                                });
                        });

                    if nav_home {
                        self.exit_fullscreen(ctx);
                        self.show_landing_page(ctx);
                    }
                    if nav_switch_folder {
                        self.open_folder_dialog(ctx);
                    }
                    if popout_restore_btn {
                        self.restore_from_popout(ctx);
                    }
                    if toggle_play_click {
                        self.toggle_play_with_osd();
                    }
                    if toggle_fs_dbl {
                        self.toggle_fullscreen(ctx);
                    }
                    if let Some(ov) = overlay_action {
                        self.apply_overlay_action(ctx, ov);
                    }
                    if let Some(ca) = controls_action {
                        match ca {
                            ControlsAction::TogglePlay => {
                                if !self.player.toggle_play() {
                                    self.flush_current_progress();
                                }
                            }
                            ControlsAction::PrevEpisode => self.play_prev(ctx),
                            ControlsAction::NextEpisode => self.play_next(ctx),
                            ControlsAction::SeekRelative(s) => {
                                self.seek_relative(s, window_focused)
                            }
                            ControlsAction::SeekPercentage(p) => self.player.seek_percentage(p),
                            ControlsAction::VolumeChanged(v) => self.player.set_volume(v),
                            ControlsAction::ToggleMute => {
                                self.player.toggle_mute();
                            }
                            ControlsAction::SpeedChanged(spd) => self.player.set_rate(spd),
                            ControlsAction::SelectSubtitleTrack(id) => {
                                self.player.set_subtitle_track(id);
                            }
                            ControlsAction::SelectAudioTrack(id) => {
                                self.player.set_audio_track(id);
                            }
                            ControlsAction::LoadExternalSubtitle => {
                                self.open_subtitle_dialog();
                            }
                            ControlsAction::AdjustSubtitleDelayMs(delta) => {
                                let cur = self.player.subtitle_delay_ms();
                                self.player.set_subtitle_delay_ms(cur + delta);
                            }
                            ControlsAction::ResetSubtitleDelay => {
                                self.player.set_subtitle_delay_ms(0);
                            }
                            ControlsAction::EnterFullscreen => self.enter_fullscreen(ctx),
                            ControlsAction::OpenPopout => self.open_popout(ctx),
                            ControlsAction::TogglePlaylist => {
                                self.is_playlist_visible = !self.is_playlist_visible;
                                if self.is_playlist_visible {
                                    self.playlist_last_active = Instant::now();
                                }
                            }
                        }
                    }
                    if let Some(sa) = sidebar_action {
                        match sa {
                            SidebarAction::SelectEpisode(p) => self.play_video_file(ctx, &p),
                            SidebarAction::AddVideo => self.add_videos_to_playlist(ctx),
                            SidebarAction::ChangeFolder => self.open_folder_dialog(ctx),
                            SidebarAction::CloseSidebar => self.is_playlist_visible = false,
                            SidebarAction::RenameVideo(p) => self.modals.open_rename(&p),
                            SidebarAction::RemoveFromPlaylist(p) => {
                                self.execute_remove_from_playlist(ctx, &p)
                            }
                            SidebarAction::DeleteVideo(p) => {
                                self.modals.open_delete_confirm(&p, None)
                            }
                            SidebarAction::OpenFileLocation(p) => {
                                if let Err(e) = open_in_explorer_safely(&p) {
                                    self.modals.open_message(
                                        "Không tìm thấy tệp",
                                        sanitize_for_log(&e.to_string()),
                                    );
                                }
                            }
                            SidebarAction::ShowProperties(p) => {
                                self.modals.properties = Some(PropertiesModal::spawn(
                                    p,
                                    self.config.vlc_dir.clone(),
                                    ctx.clone(),
                                ));
                            }
                        }
                    }
                }
            }
        }

        // Floating Mini Player OS Window
        if self.is_popout_open {
            let pop_out = show_floating_mini_player(
                ctx,
                self.app_icon.clone(),
                self.video_texture.as_ref(),
                self.video_aspect,
                &mut self.popout_overlay,
                &cur_title,
                is_playing,
                current_ms,
                total_ms,
                volume,
                is_muted,
            );
            if pop_out.volume_wheel_delta != 0 {
                self.player
                    .change_volume_relative(pop_out.volume_wheel_delta);
            }
            if let Some(act) = pop_out.overlay_action {
                self.apply_overlay_action(ctx, act);
            }
            if pop_out.restore_requested {
                self.restore_from_popout(ctx);
            }
        }

        // Seekbar Hover Thumbnail Preview Popup
        if let Some((hover_ms, pos, top_y)) = pending_hover_preview {
            if window_focused && !self.modals.any_open() {
                self.show_seek_hover_preview(ctx, hover_ms, pos, top_y);
            }
        }

        // Update Modal (GitHub Releases checker & one-click updater)
        if let Some(upd_act) = render_update_modal(ctx, &mut self.updater) {
            self.handle_landing_action(ctx, upd_act);
        }

        // Settings, Cache Cleanup & Shortcuts Modal (F1 or Left Rail)
        if self.settings_modal.open {
            let (thumb_count, thumb_bytes) = measure_thumb_cache(&self.config.thumb_cache_dir);
            let seg_count = self.history.count_episode_segments();
            let screenshot_dir =
                resolve_screenshot_dir(&self.config.base_dir, &self.config.user_data_dir);
            if let Some(set_act) = render_settings_modal(
                ctx,
                &mut self.settings_modal,
                thumb_count,
                thumb_bytes,
                seg_count,
                self.auto_detect_segments,
                &screenshot_dir,
            ) {
                self.handle_landing_action(ctx, set_act);
            }
        }

        // Modal Dialogs (Rename, Delete Confirmation, Warning, 4-Tab Video Properties)
        let props_thumb_key = self
            .modals
            .properties
            .as_ref()
            .map(|pr| normalize_path_key(&pr.file_path));
        if let Some(ref key) = props_thumb_key {
            if !self.thumb_textures.contains_key(key) {
                if let Some(ref pr) = self.modals.properties {
                    if let Some(cached) =
                        get_cached_thumbnail(&pr.file_path, &self.config.thumb_cache_dir)
                    {
                        if let Some(tex) =
                            load_image_texture(ctx, &format!("thumb_{key}"), &cached)
                        {
                            self.thumb_textures.insert(key.clone(), tex);
                        }
                    } else {
                        self.thumb_worker.enqueue(pr.file_path.clone());
                    }
                }
            }
        }
        let props_tex_ref = props_thumb_key
            .as_ref()
            .and_then(|k| self.thumb_textures.get(k));

        if let Some(outcome) = self.modals.render_all(ctx, props_tex_ref) {
            match outcome {
                DialogOutcome::ConfirmRename {
                    old_path,
                    new_name_raw,
                    ext,
                } => self.execute_rename(ctx, &old_path, &new_name_raw, &ext),
                DialogOutcome::ConfirmDeleteRecycle(p) => {
                    self.execute_delete_from_disk(ctx, &p, true)
                }
                DialogOutcome::ConfirmDeletePermanent(p) => {
                    self.execute_delete_from_disk(ctx, &p, false)
                }
                DialogOutcome::OpenFileLocation(p) => {
                    if let Err(e) = open_in_explorer_safely(&p) {
                        self.modals.open_message(
                            "Không thể mở thư mục",
                            sanitize_for_log(&e.to_string()),
                        );
                    }
                }
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        set_display_keep_awake(false);
        self.save_user_settings();
        self.flush_current_progress();
        self.folder_watcher.stop();
        self.segment_worker.stop();
        self.preview_manager.stop();
        self.thumb_worker.stop();
        self.player.release_media();
        self.history.sync_all_and_close(true);
    }
}
