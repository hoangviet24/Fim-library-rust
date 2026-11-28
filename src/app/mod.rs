use std::collections::HashMap;
use std::env;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{
    vec2, Align, CentralPanel, Color32, ColorImage, Context, CornerRadius, CursorIcon, IconData,
    Key, Layout, RichText, Sense, Stroke, TextureHandle, TextureOptions, ViewportBuilder,
    ViewportCommand,
};

use crate::config::{
    AppConfig, APP_NAME, APP_USER_MODEL_ID, VALID_VIDEO_EXTENSIONS,
};
use crate::database::HistoryDatabase;
use crate::filesystem::{
    open_in_explorer_safely, register_windows_open_with, safe_delete_file, safe_rename_file,
    spawn_single_instance_listener, try_forward_to_running_instance, IpcEvent,
};
use crate::history::HistoryService;
use crate::library::VideoLibrary;
use crate::player::{invalidate_metadata_cache, MediaEngine, PlayerState};
use crate::playlist::PlaylistManager;
use crate::security::{
    clear_application_data, sanitize_for_log, validate_directory_path, validate_media_input,
    validate_new_filename, validate_video_path, verify_runtime_integrity, AuthorizedScope,
    ErrorCode,
};
use crate::thumbnail::{
    get_cached_thumbnail, invalidate_thumbnail, relocate_thumbnail, PreviewManager,
    ThumbnailWorker,
};
use crate::ui::controls::{
    render_seek_preview_popup, ControlsAction, ControlsBarProps, ControlsBarState,
};
use crate::ui::dialogs::{DialogOutcome, ModalManager, PropertiesModal};
use crate::ui::floating::{
    draw_aspect_fitted_video, render_popout_placeholder, show_floating_mini_player,
};
use crate::ui::fullscreen::{is_hwnd_foreground, FullscreenController};
use crate::ui::landing::{render_landing_page, LandingAction};
use crate::ui::overlay::{OverlayAction, OverlayController, OverlayMode};
use crate::ui::sidebar::{render_playlist_sidebar, SidebarAction};
use crate::ui::theme::{
    apply_win32_window_polish, border_subtle, configure_fluent_theme, extract_hwnd,
    load_viewport_icon, set_process_app_user_model_id, COLOR_BG_APP, COLOR_TEXT_PRIMARY,
};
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
    preview_manager: PreviewManager,
    preview_texture: Option<TextureHandle>,
    last_preview_key: Option<(String, u64)>,

    controls_state: ControlsBarState,
    main_overlay: OverlayController,
    popout_overlay: OverlayController,
    fullscreen: FullscreenController,
    is_playlist_visible: bool,
    is_popout_open: bool,

    modals: ModalManager,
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
            preview_manager,
            preview_texture: None,
            last_preview_key: None,
            controls_state: ControlsBarState::default(),
            main_overlay: OverlayController::default(),
            popout_overlay: OverlayController::default(),
            fullscreen: FullscreenController::default(),
            is_playlist_visible: true,
            is_popout_open: false,
            modals,
            ipc_rx,
            last_tick: Instant::now(),
        };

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
        } else {
            match validate_media_input(&path.to_string_lossy(), VALID_VIDEO_EXTENSIONS) {
                Ok(safe_file) => self.play_single_file(ctx, &safe_file),
                Err(e) => self
                    .modals
                    .open_message("Đường dẫn không hợp lệ", sanitize_for_log(&e.to_string())),
            }
        }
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
        self.folder_label = lib.root_folder_label.clone();
        self.playlist.set_groups(lib.groups.clone());
        self.view = ActiveView::Player;
        self.queue_missing_thumbnails_for_current_group(ctx);

        if let Some(first) = lib.first_video() {
            self.play_video_file(ctx, &first);
        }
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
        let mut missing = Vec::new();
        for ep in self.playlist.all_episodes() {
            if self.thumb_textures.contains_key(&ep.norm_key) {
                continue;
            }
            if let Some(cached) = get_cached_thumbnail(&ep.path, &self.config.thumb_cache_dir) {
                if let Some(tex) =
                    load_image_texture(ctx, &format!("thumb_{}", ep.norm_key), &cached)
                {
                    self.thumb_textures.insert(ep.norm_key.clone(), tex);
                    continue;
                }
            }
            missing.push(ep.path.clone());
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
        if self.is_popout_open {
            self.popout_overlay.show_from_explicit_action(true);
        } else {
            self.main_overlay.show_from_explicit_action(window_focused);
        }
    }

    fn enter_fullscreen(&mut self, ctx: &Context) {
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

    fn exit_fullscreen(&mut self, ctx: &Context) {
        if !self.fullscreen.is_active() {
            return;
        }
        self.fullscreen.exit(ctx, self.hwnd);
        self.main_overlay.hide_immediately(false);
    }

    fn toggle_fullscreen(&mut self, ctx: &Context) {
        if self.fullscreen.is_active() {
            self.exit_fullscreen(ctx);
        } else {
            self.enter_fullscreen(ctx);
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
        if self.modals.any_open() || ctx.wants_keyboard_input() {
            return;
        }

        enum KeyCmd {
            TogglePlay,
            Seek(f64),
            Vol(i32),
            Mute,
            ToggleFs,
            ExitFs,
            Prev,
            Next,
            TogglePlaylist,
            OpenFolder,
            OpenFile,
            Speed(f32),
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
                } else if i.key_pressed(Key::ArrowUp) {
                    cmd = Some(KeyCmd::Vol(5));
                } else if i.key_pressed(Key::ArrowDown) {
                    cmd = Some(KeyCmd::Vol(-5));
                } else if i.key_pressed(Key::M) {
                    cmd = Some(KeyCmd::Mute);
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
                }
            }
        });

        if let Some(c) = cmd {
            match c {
                KeyCmd::TogglePlay => {
                    let now_playing = self.player.toggle_play();
                    if !now_playing {
                        self.flush_current_progress();
                    }
                }
                KeyCmd::Seek(s) => self.seek_relative(s, window_focused),
                KeyCmd::Vol(d) => self.player.change_volume_relative(d),
                KeyCmd::Mute => {
                    self.player.toggle_mute();
                }
                KeyCmd::ToggleFs => self.toggle_fullscreen(ctx),
                KeyCmd::ExitFs => self.exit_fullscreen(ctx),
                KeyCmd::Prev => self.play_prev(ctx),
                KeyCmd::Next => self.play_next(ctx),
                KeyCmd::TogglePlaylist => {
                    self.is_playlist_visible = !self.is_playlist_visible;
                }
                KeyCmd::OpenFolder => self.open_folder_dialog(ctx),
                KeyCmd::OpenFile => self.open_file_dialog(ctx),
                KeyCmd::Speed(d) => self.player.adjust_rate(d),
            }
        }
    }

    // -------------------- BACKGROUND POLLING & PROGRESS TICK --------------------

    fn pump_background_events(&mut self, ctx: &Context) {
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
            if let Some(tex) = load_image_texture(ctx, &format!("thumb_{key}"), &ev.thumb_path) {
                self.thumb_textures.insert(key, tex);
            }
        }

        // 3. Upload latest decoded video frame into GPU texture
        if let Some(snap) = self.player.poll_frame(self.last_video_frame_seq) {
            self.last_video_frame_seq = snap.seq;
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
                        self.play_next(ctx);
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
                    }
                }
                ctx.request_repaint_after(Duration::from_millis(350));
            }
        } else if self.player.is_playing() {
            ctx.request_repaint_after(Duration::from_millis(350));
        }
    }

    fn apply_overlay_action(&mut self, ctx: &Context, act: OverlayAction) {
        match act {
            OverlayAction::TogglePlay => {
                if !self.player.toggle_play() {
                    self.flush_current_progress();
                }
            }
            OverlayAction::PrevEpisode => self.play_prev(ctx),
            OverlayAction::NextEpisode => self.play_next(ctx),
            OverlayAction::SeekRelative(s) => self.seek_relative(s, true),
            OverlayAction::SeekPercentage(p) => self.player.seek_percentage(p),
            OverlayAction::VolumeChanged(v) => self.player.set_volume(v),
            OverlayAction::ToggleMute => {
                self.player.toggle_mute();
            }
            OverlayAction::EnterFullscreen => self.enter_fullscreen(ctx),
            OverlayAction::ExitFullscreen => self.exit_fullscreen(ctx),
            OverlayAction::RestoreFromPopout => self.restore_from_popout(ctx),
        }
    }

    fn show_seek_hover_preview(&mut self, ctx: &Context, hover_ms: i64, pos: egui::Pos2, top_y: f32) {
        let Some(ref cur_path) = self.current_video_path.clone() else {
            return;
        };
        let bucket = PreviewManager::bucket_for_ms(hover_ms);
        let norm_key = normalize_path_key(cur_path);

        if let Some(img_arc) = self.preview_manager.get_or_request(cur_path, hover_ms) {
            let key = (norm_key, bucket);
            if self.last_preview_key.as_ref() != Some(&key) {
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
            }
        }
        render_seek_preview_popup(
            ctx,
            hover_ms,
            pos.x,
            top_y,
            self.preview_texture.as_ref(),
        );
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
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or("Chưa phát video")
            .to_string();
        let is_playing = self.player.is_playing();
        let current_ms = self.player.time_ms();
        let total_ms = self.player.length_ms();
        let volume = self.player.volume();
        let is_muted = self.player.is_muted();
        let speed = self.player.rate();

        let mut pending_hover_preview: Option<(i64, egui::Pos2, f32)> = None;

        if self.fullscreen.is_active() {
            // ---------------- BORDERLESS FULLSCREEN VIEW ----------------
            CentralPanel::default()
                .frame(egui::Frame::NONE.fill(Color32::BLACK))
                .show(ctx, |ui| {
                    let full_rect = ctx.screen_rect();
                    ui.set_clip_rect(full_rect);
                    let resp = ui.allocate_rect(full_rect, Sense::click());

                    draw_aspect_fitted_video(
                        ui,
                        full_rect,
                        self.video_texture.as_ref(),
                        self.video_aspect,
                    );

                    if resp.double_clicked() && !self.modals.any_open() {
                        self.exit_fullscreen(ctx);
                    }
                    let wheel = ui.input(|i| i.smooth_scroll_delta.y);
                    if wheel.abs() > 0.5 && !self.modals.any_open() {
                        self.player
                            .change_volume_relative(if wheel > 0.0 { 5 } else { -5 });
                    }

                    self.main_overlay.update_frame(
                        ctx,
                        window_focused && !self.modals.any_open(),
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
                    );
                    if let Some(a) = ov_act {
                        self.apply_overlay_action(ctx, a);
                    }
                    if ov_hover.is_some() {
                        pending_hover_preview = ov_hover;
                    }
                });
        } else {
            match self.view {
                ActiveView::Landing => {
                    let recent = self.history.recent_existing_videos(3);
                    let mut land_act = None;
                    CentralPanel::default()
                        .frame(egui::Frame::NONE.fill(COLOR_BG_APP))
                        .show(ctx, |ui| {
                            land_act = render_landing_page(
                                ui,
                                self.logo_texture.as_ref(),
                                &recent,
                                is_hovering_drop,
                                self.config.storage_warning.as_deref(),
                            );
                        });

                    if let Some(act) = land_act {
                        match act {
                            LandingAction::OpenFolder => self.open_folder_dialog(ctx),
                            LandingAction::OpenFile => self.open_file_dialog(ctx),
                            LandingAction::ResumeVideo(p) => self.play_single_file(ctx, &p),
                        }
                    }
                }
                ActiveView::Player => {
                    let mut sidebar_action = None;
                    let mut controls_action = None;
                    let mut overlay_action = None;
                    let mut popout_restore_btn = false;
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
                            if self.is_playlist_visible {
                                egui::SidePanel::right("fmp_right_playlist_panel")
                                    .resizable(true)
                                    .default_width(345.0)
                                    .width_range(315.0..=420.0)
                                    .frame(
                                        egui::Frame::NONE
                                            .fill(COLOR_BG_APP)
                                            .inner_margin(egui::Margin {
                                                left: 12,
                                                right: 0,
                                                top: 0,
                                                bottom: 0,
                                            }),
                                    )
                                    .show_inside(ui, |ui| {
                                        let prev_grp = self.playlist.current_group().to_string();
                                        sidebar_action = render_playlist_sidebar(
                                            ui,
                                            &mut self.playlist,
                                            &self.history,
                                            &self.thumb_textures,
                                        );
                                        if self.playlist.current_group() != prev_grp {
                                            self.queue_missing_thumbnails_for_current_group(ctx);
                                        }
                                    });
                            }

                            CentralPanel::default()
                                .frame(egui::Frame::NONE.fill(COLOR_BG_APP))
                                .show_inside(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 10.0;

                                    // Top Navigation Bar (`🏠 Trang chủ`, Folder Path, `📁 Đổi thư mục`)
                                    ui.horizontal(|ui| {
                                        let btn_home = egui::Button::new(
                                            RichText::new("🏠 Trang chủ")
                                                .size(12.5)
                                                .color(COLOR_TEXT_PRIMARY),
                                        )
                                        .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 14))
                                        .stroke(Stroke::new(1.0_f32, border_subtle()))
                                        .corner_radius(CornerRadius::same(8))
                                        .min_size(vec2(106.0, 34.0));
                                        let r_home = ui
                                            .add(btn_home)
                                            .on_hover_text("Quay lại màn hình chính");
                                        if r_home.hovered() {
                                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                        }
                                        if r_home.clicked() {
                                            nav_home = true;
                                        }

                                        let switch_w = 122.0;
                                        let path_max_w =
                                            (ui.available_width() - switch_w - 14.0).max(40.0);
                                        ui.add_sized(
                                            vec2(path_max_w, 22.0),
                                            egui::Label::new(
                                                RichText::new(&self.folder_label)
                                                    .size(12.0)
                                                    .color(Color32::from_rgb(0x88, 0x88, 0x88)),
                                            )
                                            .truncate(),
                                        );

                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                let btn_sw = egui::Button::new(
                                                    RichText::new("📁 Đổi thư mục")
                                                        .size(12.5)
                                                        .color(COLOR_TEXT_PRIMARY),
                                                )
                                                .fill(Color32::from_rgba_unmultiplied(
                                                    255, 255, 255, 14,
                                                ))
                                                .stroke(Stroke::new(1.0_f32, border_subtle()))
                                                .corner_radius(CornerRadius::same(8))
                                                .min_size(vec2(switch_w, 34.0));
                                                let r_sw = ui.add(btn_sw);
                                                if r_sw.hovered() {
                                                    ui.ctx()
                                                        .set_cursor_icon(CursorIcon::PointingHand);
                                                }
                                                if r_sw.clicked() {
                                                    nav_switch_folder = true;
                                                }
                                            },
                                        );
                                    });

                                    // Reserve bottom height for 3-row Minimalist PlayerControlsBar (`104 px`)
                                    let controls_h = 104.0f32;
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
                                        draw_aspect_fitted_video(
                                            ui,
                                            video_rect,
                                            self.video_texture.as_ref(),
                                            self.video_aspect,
                                        );

                                        if v_resp.double_clicked() && !self.modals.any_open() {
                                            toggle_fs_dbl = true;
                                        }

                                        let allow_hover = self.main_overlay.update_frame(
                                            ctx,
                                            window_focused && !self.modals.any_open(),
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
                                        );
                                        overlay_action = ov_act;
                                        let _ = allow_hover;
                                    }

                                    // Bottom Controls Bar
                                    let allow_bar_popups =
                                        window_focused && !self.modals.any_open();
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
                                        },
                                    );
                                    controls_action = ctrl_res.action;
                                    if ctrl_res.hover_seek_ms.is_some() {
                                        pending_hover_preview = ctrl_res.hover_seek_ms;
                                    }
                                });
                        });

                    if nav_home {
                        self.show_landing_page(ctx);
                    }
                    if nav_switch_folder {
                        self.open_folder_dialog(ctx);
                    }
                    if popout_restore_btn {
                        self.restore_from_popout(ctx);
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
                            ControlsAction::EnterFullscreen => self.enter_fullscreen(ctx),
                            ControlsAction::OpenPopout => self.open_popout(ctx),
                            ControlsAction::TogglePlaylist => {
                                self.is_playlist_visible = !self.is_playlist_visible;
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
        self.flush_current_progress();
        self.preview_manager.stop();
        self.thumb_worker.stop();
        self.player.release_media();
        self.history.sync_all_and_close(true);
    }
}

fn load_image_texture(ctx: &Context, name: &str, path: &Path) -> Option<TextureHandle> {
    if !path.is_file() {
        return None;
    }
    let dyn_img = image::open(path).ok()?;
    let rgba = dyn_img.into_rgba8();
    let (w, h) = rgba.dimensions();
    let color_img = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
    Some(ctx.load_texture(name.to_string(), color_img, TextureOptions::LINEAR))
}
