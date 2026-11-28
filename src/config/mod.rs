use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Supported video extensions (all lowercase, leading dot).
pub const VALID_VIDEO_EXTENSIONS: &[&str] = &[
    ".mp4", ".mkv", ".avi", ".mov", ".flv", ".wmv", ".webm", ".m4v", ".ts",
];

/// Supported external subtitle extensions.
pub const VALID_SUBTITLE_EXTENSIONS: &[&str] = &[".srt", ".ass", ".ssa", ".vtt"];

/// Windows Application User Model ID for Taskbar grouping & icon identity.
pub const APP_USER_MODEL_ID: &str = "FluentMediaPlayer.App.1.0";

/// Named Pipe / Single-Instance IPC identifier (scoped per Windows user).
pub const IPC_PIPE_BASE_NAME: &str = "FluentMediaPlayer_SingleInstance_IPC";

/// Application display name and version.
pub const APP_NAME: &str = "Fluent Media Player";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Execution mode determining how application data is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionMode {
    /// `portable.mode` exists beside `FluentMediaPlayer.exe`; data stored in `<exe_dir>/data/`.
    Portable,
    /// Normal installed build; data stored in `%APPDATA%\FluentMediaPlayer`.
    Installed,
    /// Running from Cargo / source tree; data stored in `<repo_root>/dev_data/`.
    Development,
}

/// Resolved runtime paths and storage status for the application.
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub mode: ExecutionMode,
    pub exe_path: PathBuf,
    pub base_dir: PathBuf,
    pub assets_dir: PathBuf,
    pub vlc_dir: PathBuf,
    pub user_data_dir: PathBuf,
    pub db_file: PathBuf,
    pub legacy_json_file: PathBuf,
    pub backup_dir: PathBuf,
    pub thumb_cache_dir: PathBuf,
    /// Non-empty if the preferred data directory (e.g., read-only Portable USB/folder) could not be written.
    pub storage_warning: Option<String>,
    /// Legacy root files from the Python source workspace (used only for non-destructive seeding in Development mode).
    pub dev_seed_db: Option<PathBuf>,
    pub dev_seed_json: Option<PathBuf>,
}

impl AppConfig {
    /// Resolve runtime directories according to Portable, Installed, or Development execution mode.
    pub fn load() -> Self {
        let exe_path = env::current_exe().unwrap_or_else(|_| PathBuf::from("FluentMediaPlayer.exe"));
        let exe_dir = exe_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));

        // Allow explicit override for isolated automated tests
        if let Ok(override_dir) = env::var("FMP_DATA_DIR") {
            let trimmed = override_dir.trim();
            if !trimmed.is_empty() {
                let data_dir = PathBuf::from(trimmed);
                let base_dir = Self::resolve_resource_base(&exe_dir);
                return Self::build_with_data_dir(
                    ExecutionMode::Development,
                    exe_path,
                    base_dir,
                    data_dir,
                    None,
                    None,
                    None,
                );
            }
        }

        let portable_marker = exe_dir.join("portable.mode");
        let is_dev_binary = Self::detect_dev_workspace(&exe_dir);

        if portable_marker.is_file() {
            let preferred_data = exe_dir.join("data");
            let (user_data_dir, warning) = match Self::ensure_writable_dir(&preferred_data) {
                Ok(()) => (preferred_data, None),
                Err(reason) => {
                    let fallback = env::temp_dir().join("FluentMediaPlayer-PortableFallback");
                    let _ = fs::create_dir_all(&fallback);
                    let msg = format!(
                        "Portable mode is active ('portable.mode' found), but '{}' is not writable ({reason}). \
                         Changes cannot be saved to the portable folder; using temporary session directory '{}' to prevent crashes.",
                        preferred_data.display(),
                        fallback.display()
                    );
                    (fallback, Some(msg))
                }
            };
            let base_dir = Self::resolve_resource_base(&exe_dir);
            return Self::build_with_data_dir(
                ExecutionMode::Portable,
                exe_path,
                base_dir,
                user_data_dir,
                warning,
                None,
                None,
            );
        }

        if let Some(workspace_root) = is_dev_binary {
            let dev_data = workspace_root.join("dev_data");
            let warning = Self::ensure_writable_dir(&dev_data).err().map(|e| {
                format!(
                    "Development data directory '{}' is not writable: {e}",
                    dev_data.display()
                )
            });
            let seed_db = Some(workspace_root.join("library.db")).filter(|p| p.is_file());
            let seed_json = Some(workspace_root.join("video_history.json")).filter(|p| p.is_file());
            return Self::build_with_data_dir(
                ExecutionMode::Development,
                exe_path,
                workspace_root,
                dev_data,
                warning,
                seed_db,
                seed_json,
            );
        }

        // Installed mode: ALWAYS %APPDATA%\FluentMediaPlayer, never Program Files.
        let appdata_base = env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData").join("Roaming")))
            .unwrap_or_else(env::temp_dir);
        let installed_data = appdata_base.join("FluentMediaPlayer");
        let warning = Self::ensure_writable_dir(&installed_data).err().map(|e| {
            format!(
                "Application data directory '{}' is not writable: {e}",
                installed_data.display()
            )
        });
        let base_dir = Self::resolve_resource_base(&exe_dir);

        Self::build_with_data_dir(
            ExecutionMode::Installed,
            exe_path,
            base_dir,
            installed_data,
            warning,
            None,
            None,
        )
    }

    /// Construct a custom configuration (used in unit and integration tests).
    pub fn for_paths(mode: ExecutionMode, base_dir: PathBuf, user_data_dir: PathBuf) -> Self {
        let warning = Self::ensure_writable_dir(&user_data_dir).err();
        Self::build_with_data_dir(
            mode,
            base_dir.join("FluentMediaPlayer.exe"),
            base_dir,
            user_data_dir,
            warning,
            None,
            None,
        )
    }

    fn build_with_data_dir(
        mode: ExecutionMode,
        exe_path: PathBuf,
        base_dir: PathBuf,
        user_data_dir: PathBuf,
        storage_warning: Option<String>,
        dev_seed_db: Option<PathBuf>,
        dev_seed_json: Option<PathBuf>,
    ) -> Self {
        let thumb_cache_dir = user_data_dir.join("thumb_cache");
        let backup_dir = user_data_dir.join("backups");
        let _ = fs::create_dir_all(&thumb_cache_dir);
        let _ = fs::create_dir_all(&backup_dir);

        // Non-destructively seed dev_data/library.db from existing Python library.db on first dev run
        let db_file = user_data_dir.join("library.db");
        if !db_file.exists() {
            if let Some(ref seed) = dev_seed_db {
                if seed.is_file() {
                    let _ = fs::copy(seed, &db_file);
                }
            }
        }

        let legacy_json_file = user_data_dir.join("video_history.json");
        if !legacy_json_file.exists() && !db_file.exists() {
            if let Some(ref seed_j) = dev_seed_json {
                if seed_j.is_file() {
                    let _ = fs::copy(seed_j, &legacy_json_file);
                }
            }
        }

        let assets_dir = base_dir.join("assets");
        let vlc_dir = Self::resolve_vlc_dir(&base_dir);

        Self {
            mode,
            exe_path,
            base_dir,
            assets_dir,
            vlc_dir,
            user_data_dir,
            db_file,
            legacy_json_file,
            backup_dir,
            thumb_cache_dir,
            storage_warning,
            dev_seed_db,
            dev_seed_json,
        }
    }

    fn resolve_resource_base(exe_dir: &Path) -> PathBuf {
        if exe_dir.join("vlc").is_dir() || exe_dir.join("assets").is_dir() {
            return exe_dir.to_path_buf();
        }
        let internal = exe_dir.join("_internal");
        if internal.join("vlc").is_dir() {
            return internal;
        }
        exe_dir.to_path_buf()
    }

    fn resolve_vlc_dir(base_dir: &Path) -> PathBuf {
        let local_vlc = base_dir.join("vlc");
        if local_vlc.join("libvlc.dll").is_file() {
            return local_vlc;
        }
        // Fallback to standard VideoLAN system installation if running unbundled in dev
        for sys_candidate in [
            r"C:\Program Files\VideoLAN\VLC",
            r"C:\Program Files (x86)\VideoLAN\VLC",
        ] {
            let p = PathBuf::from(sys_candidate);
            if p.join("libvlc.dll").is_file() {
                return p;
            }
        }
        local_vlc
    }

    fn detect_dev_workspace(exe_dir: &Path) -> Option<PathBuf> {
        // Check if running from `<workspace>/target/{debug,release}/FluentMediaPlayer.exe`
        if let Some(target_dir) = exe_dir.parent() {
            if target_dir.file_name().and_then(|n| n.to_str()) == Some("target") {
                if let Some(root) = target_dir.parent() {
                    if root.join("Cargo.toml").is_file() {
                        return Some(root.to_path_buf());
                    }
                }
            }
        }
        None
    }

    pub fn ensure_writable_dir(dir: &Path) -> Result<(), String> {
        fs::create_dir_all(dir).map_err(|e| format!("cannot create directory: {e}"))?;
        let probe_name = format!(".write_probe_{}", std::process::id());
        let probe_path = dir.join(probe_name);
        fs::write(&probe_path, b"ok").map_err(|e| format!("write test failed: {e}"))?;
        let _ = fs::remove_file(&probe_path);
        Ok(())
    }

    pub fn is_portable(&self) -> bool {
        self.mode == ExecutionMode::Portable
    }

    pub fn logo_ico_path(&self) -> PathBuf {
        self.assets_dir.join("logo.ico")
    }

    pub fn logo_png_path(&self) -> PathBuf {
        let transparent = self.assets_dir.join("logo-transparent.png");
        if transparent.is_file() {
            transparent
        } else {
            self.assets_dir.join("logo.png")
        }
    }
}

pub fn has_valid_video_extension(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    VALID_VIDEO_EXTENSIONS.iter().any(|ext| lower.ends_with(ext))
}
