pub mod housekeeper;
pub mod watcher;

pub use housekeeper::{
    measure_thumb_cache, run_local_cleanup, spawn_background_housekeeper, CleanupReport,
    SEGMENTS_MAX_AGE_DAYS, THUMB_MAX_AGE_DAYS, THUMB_MAX_BYTES,
};
pub use watcher::FolderWatcher;

use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use crate::config::{IPC_PIPE_BASE_NAME, VALID_VIDEO_EXTENSIONS};
use crate::security::integrity::validate_ipc_payload;
use crate::security::path_guard::{
    is_path_contained, is_reparse_point_or_symlink, resolve_real_clean_path,
    validate_directory_path, validate_new_filename, validate_path, validate_video_path,
    AuthorizedScope, ErrorCode, SecurityError,
};
use crate::utils::normalize_path_key;

const RETRY_DELAYS_MS: &[u64] = &[80, 150, 250, 400];

fn is_sharing_or_lock_io_error(err: &io::Error) -> bool {
    matches!(err.raw_os_error(), Some(32 | 33))
}

fn probe_file_unlocked(abs_path: &Path) -> Result<(), SecurityError> {
    match OpenOptions::new().read(true).open(abs_path) {
        Ok(_) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Err(SecurityError::new(
            ErrorCode::NotFound,
            format!("Tệp không còn tồn tại: {}", abs_path.display()),
        )),
        Err(err) if is_sharing_or_lock_io_error(&err) => Err(SecurityError::new(
            ErrorCode::FileLocked,
            format!(
                "Tệp đang được tiến trình khác sử dụng: {}",
                abs_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default()
            ),
        )),
        Err(err) if err.kind() == io::ErrorKind::PermissionDenied => Err(SecurityError::new(
            ErrorCode::PermissionDenied,
            format!(
                "Không đủ quyền truy cập tệp: {}",
                abs_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default()
            ),
        )),
        Err(_) => Ok(()),
    }
}

/// Safely walk `root_folder` recursively without following symlinks or NTFS junctions,
/// grouping videos by containing folder (`"Tất cả tập phim"` for root files, relative path for subfolders).
pub fn safe_walk_videos(
    root_folder: &Path,
    valid_extensions: &[&str],
    max_depth: usize,
    max_files: usize,
) -> Result<Vec<(String, Vec<PathBuf>)>, SecurityError> {
    let abs_root = validate_directory_path(&root_folder.to_string_lossy())?;
    let real_root = resolve_real_clean_path(&abs_root).unwrap_or_else(|| abs_root.clone());

    let mut groups: Vec<(String, Vec<PathBuf>)> = Vec::new();
    let mut total_found = 0usize;

    fn visit_dir(
        current_dir: &Path,
        abs_root: &Path,
        real_root: &Path,
        depth: usize,
        max_depth: usize,
        max_files: usize,
        valid_extensions: &[&str],
        total_found: &mut usize,
        groups: &mut Vec<(String, Vec<PathBuf>)>,
    ) {
        if *total_found >= max_files {
            return;
        }
        if !is_path_contained(current_dir, real_root) {
            return;
        }

        let Ok(rd) = fs::read_dir(current_dir) else {
            return;
        };

        let mut subdirs = Vec::new();
        let mut group_videos = Vec::new();

        for entry_res in rd {
            let Ok(entry) = entry_res else { continue };
            let full_path = entry.path();

            if is_reparse_point_or_symlink(&full_path) {
                continue;
            }
            if !is_path_contained(&full_path, real_root) {
                continue;
            }

            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_dir() {
                if depth < max_depth {
                    subdirs.push(full_path);
                }
            } else if ft.is_file() {
                let fname_lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if valid_extensions
                    .iter()
                    .any(|ext| fname_lower.ends_with(&ext.to_ascii_lowercase()))
                {
                    group_videos.push(full_path);
                    *total_found += 1;
                    if *total_found >= max_files {
                        break;
                    }
                }
            }
        }

        if !group_videos.is_empty() {
            group_videos.sort_by_key(|p| normalize_path_key(p));
            let group_name = match current_dir.strip_prefix(abs_root) {
                Ok(rel) if rel.as_os_str().is_empty() => "Tất cả tập phim".to_string(),
                Ok(rel) => rel.to_string_lossy().replace('/', r"\"),
                Err(_) => "Tất cả tập phim".to_string(),
            };
            groups.push((group_name, group_videos));
        }

        subdirs.sort_by_key(|p| normalize_path_key(p));
        for sub in subdirs {
            if *total_found >= max_files {
                break;
            }
            visit_dir(
                &sub,
                abs_root,
                real_root,
                depth + 1,
                max_depth,
                max_files,
                valid_extensions,
                total_found,
                groups,
            );
        }
    }

    visit_dir(
        &abs_root,
        &abs_root,
        &real_root,
        0,
        max_depth,
        max_files,
        valid_extensions,
        &mut total_found,
        &mut groups,
    );

    Ok(groups)
}

/// Safely discover sibling video files in the same folder when opening a single file.
pub fn scan_sibling_videos(video_file: &Path, valid_extensions: &[&str]) -> Vec<PathBuf> {
    let Some(folder) = video_file.parent() else {
        return vec![video_file.to_path_buf()];
    };

    let mut siblings = Vec::new();
    if let Ok(rd) = fs::read_dir(folder) {
        for entry in rd.flatten() {
            let path = entry.path();
            if is_reparse_point_or_symlink(&path) {
                continue;
            }
            if let Ok(valid) = validate_video_path(&path.to_string_lossy(), valid_extensions) {
                siblings.push(valid);
            }
        }
    }

    siblings.sort_by_key(|p| normalize_path_key(p));
    let target_key = normalize_path_key(video_file);
    if siblings.is_empty() || !siblings.iter().any(|p| normalize_path_key(p) == target_key) {
        vec![video_file.to_path_buf()]
    } else {
        siblings
    }
}

/// Move a file to the Windows Recycle Bin using `SHFileOperationW` (`FOF_ALLOWUNDO`),
/// retrying briefly if libVLC or Windows Explorer is releasing a file handle.
pub fn move_to_recycle_bin(file_path: &Path) -> Result<(), SecurityError> {
    let abs_path = validate_path(&file_path.to_string_lossy(), false)?;
    if !abs_path.exists() {
        return Err(SecurityError::new(
            ErrorCode::NotFound,
            format!("Tệp video không còn tồn tại: {}", abs_path.display()),
        ));
    }

    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::{
            SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
            FO_DELETE, SHFILEOPSTRUCTW,
        };

        let mut last_rc = 0i32;
        for attempt in 0..=RETRY_DELAYS_MS.len() {
            match probe_file_unlocked(&abs_path) {
                Ok(()) => {}
                Err(err) if err.code == ErrorCode::FileLocked && attempt < RETRY_DELAYS_MS.len() => {
                    thread::sleep(Duration::from_millis(RETRY_DELAYS_MS[attempt]));
                    continue;
                }
                Err(err) => return Err(err),
            }

            // `SHFileOperationW` requires a DOUBLE-null-terminated UTF-16 string (`\0\0`)
            let mut double_null_wide: Vec<u16> = abs_path.as_os_str().encode_wide().collect();
            double_null_wide.push(0);
            double_null_wide.push(0);

            let mut op = SHFILEOPSTRUCTW {
                hwnd: std::ptr::null_mut(),
                wFunc: FO_DELETE,
                pFrom: double_null_wide.as_ptr(),
                pTo: std::ptr::null(),
                fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as u16,
                fAnyOperationsAborted: 0,
                hNameMappings: std::ptr::null_mut(),
                lpszProgressTitle: std::ptr::null(),
            };

            // SAFETY: `op` points to a valid `SHFILEOPSTRUCTW` whose `pFrom` buffer is double-NUL terminated
            // and outlives the synchronous `SHFileOperationW` call.
            let rc = unsafe { SHFileOperationW(&mut op) };
            last_rc = rc;

            if rc == 0 && op.fAnyOperationsAborted == 0 && !abs_path.exists() {
                return Ok(());
            }

            if matches!(rc, 32 | 33 | 0x78) && attempt < RETRY_DELAYS_MS.len() {
                thread::sleep(Duration::from_millis(RETRY_DELAYS_MS[attempt]));
                continue;
            }
            break;
        }

        if matches!(last_rc, 5 | 0x78) {
            if let Err(err) = OpenOptions::new().read(true).write(true).open(&abs_path) {
                if is_sharing_or_lock_io_error(&err) {
                    return Err(SecurityError::new(
                        ErrorCode::FileLocked,
                        format!(
                            "Tệp đang bị khóa bởi ứng dụng khác: {}",
                            abs_path
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or_default()
                        ),
                    ));
                }
                if err.kind() == io::ErrorKind::PermissionDenied {
                    return Err(SecurityError::new(
                        ErrorCode::PermissionDenied,
                        format!(
                            "Không đủ quyền xóa tệp: {}",
                            abs_path
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or_default()
                        ),
                    ));
                }
            }
        }

        Err(SecurityError::new(
            ErrorCode::RecycleFailed,
            format!("Không thể đưa tệp vào Recycle Bin (mã Win32: 0x{last_rc:X})."),
        ))
    }

    #[cfg(not(windows))]
    {
        Err(SecurityError::new(
            ErrorCode::RecycleFailed,
            "Recycle Bin chỉ khả dụng trên Windows.",
        ))
    }
}

/// Safely delete a video file (preferring Windows Recycle Bin, checking `AuthorizedScope`,
/// and unlinking only the link itself if the target is a symlink/reparse point).
pub fn safe_delete_file(
    file_path: &Path,
    scope: Option<&AuthorizedScope>,
    use_recycle_bin: bool,
    allow_outside_scope: bool,
) -> Result<PathBuf, SecurityError> {
    let abs_target = validate_path(&file_path.to_string_lossy(), false)?;

    if is_reparse_point_or_symlink(&abs_target) {
        if let (Some(sc), false) = (scope, allow_outside_scope) {
            let parent_ok = abs_target
                .parent()
                .map(|p| sc.is_within_scope(p, true))
                .unwrap_or(false);
            if !parent_ok && !sc.is_within_scope(&abs_target, false) {
                return Err(SecurityError::new(
                    ErrorCode::OutsideScope,
                    "Liên kết tệp nằm ngoài phạm vi thư mục đã mở.",
                ));
            }
        }
        fs::remove_file(&abs_target).map_err(|err| {
            if err.kind() == io::ErrorKind::NotFound {
                SecurityError::new(ErrorCode::NotFound, "Liên kết tệp không còn tồn tại.")
            } else if is_sharing_or_lock_io_error(&err) {
                SecurityError::new(
                    ErrorCode::FileLocked,
                    "Tệp đang được sử dụng bởi tiến trình khác.",
                )
            } else {
                SecurityError::new(
                    ErrorCode::PermissionDenied,
                    format!("Không thể gỡ liên kết tệp: {err}"),
                )
            }
        })?;
        return Ok(abs_target);
    }

    if let (Some(sc), false) = (scope, allow_outside_scope) {
        if !sc.is_within_scope(&abs_target, true) {
            return Err(SecurityError::new(
                ErrorCode::OutsideScope,
                format!(
                    "Tệp nằm ngoài phạm vi thư mục người dùng đã chọn: {}",
                    abs_target.display()
                ),
            ));
        }
    }

    if !abs_target.exists() {
        return Err(SecurityError::new(
            ErrorCode::NotFound,
            format!("Tệp video không còn tồn tại trên ổ đĩa: {}", abs_target.display()),
        ));
    }

    if use_recycle_bin && cfg!(windows) {
        move_to_recycle_bin(&abs_target)?;
        return Ok(abs_target);
    }

    for attempt in 0..=RETRY_DELAYS_MS.len() {
        match fs::remove_file(&abs_target) {
            Ok(()) => return Ok(abs_target),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                return Err(SecurityError::new(
                    ErrorCode::NotFound,
                    format!("Tệp video không còn tồn tại: {}", abs_target.display()),
                ))
            }
            Err(err) if is_sharing_or_lock_io_error(&err) && attempt < RETRY_DELAYS_MS.len() => {
                thread::sleep(Duration::from_millis(RETRY_DELAYS_MS[attempt]));
            }
            Err(err) if is_sharing_or_lock_io_error(&err) => {
                return Err(SecurityError::new(
                    ErrorCode::FileLocked,
                    format!(
                        "Tệp đang bị khóa bởi ứng dụng khác: {}",
                        abs_target
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or_default()
                    ),
                ))
            }
            Err(err) => {
                return Err(SecurityError::new(
                    ErrorCode::PermissionDenied,
                    format!("Không thể xóa tệp: {err}"),
                ))
            }
        }
    }

    Err(SecurityError::new(
        ErrorCode::FileLocked,
        "Tệp đang bị khóa bởi ứng dụng khác.",
    ))
}

/// Safely rename a video file inside its containing directory, preserving extension,
/// blocking symlink manipulation, preventing accidental overwrite, and updating `AuthorizedScope`.
pub fn safe_rename_file(
    old_path: &Path,
    new_filename_raw: &str,
    required_ext: &str,
    scope: Option<&mut AuthorizedScope>,
    allow_overwrite: bool,
    allow_outside_scope: bool,
) -> Result<PathBuf, SecurityError> {
    let abs_old = validate_path(&old_path.to_string_lossy(), false)?;
    if !abs_old.exists() {
        return Err(SecurityError::new(
            ErrorCode::NotFound,
            format!("Tệp video không tồn tại trên ổ đĩa: {}", abs_old.display()),
        ));
    }
    if is_reparse_point_or_symlink(&abs_old) {
        return Err(SecurityError::new(
            ErrorCode::Symlink,
            "Không cho phép đổi tên trực tiếp Symbolic Link / Reparse Point.",
        ));
    }

    if let Some(ref sc) = scope {
        if !allow_outside_scope && !sc.is_within_scope(&abs_old, true) {
            return Err(SecurityError::new(
                ErrorCode::OutsideScope,
                format!(
                    "Tệp nằm ngoài phạm vi thư mục người dùng đã chọn: {}",
                    abs_old.display()
                ),
            ));
        }
    }

    let new_name = validate_new_filename(new_filename_raw, required_ext)?;
    let parent_dir = abs_old.parent().ok_or_else(|| {
        SecurityError::new(ErrorCode::InvalidPath, "Thư mục cha của tệp không hợp lệ.")
    })?;
    let abs_new = parent_dir.join(&new_name);

    if abs_new.parent() != Some(parent_dir) || !is_path_contained(&abs_new, parent_dir) {
        return Err(SecurityError::new(
            ErrorCode::Traversal,
            "Tệp sau khi đổi tên bắt buộc phải nằm trong cùng thư mục gốc.",
        ));
    }

    if abs_new == abs_old {
        return Ok(abs_new);
    }

    let same_case_insensitive = normalize_path_key(&abs_new) == normalize_path_key(&abs_old);
    if abs_new.exists() && !same_case_insensitive && !allow_overwrite {
        return Err(SecurityError::new(
            ErrorCode::AlreadyExists,
            format!("Đã tồn tại một tệp khác cùng tên trong thư mục: {new_name}"),
        ));
    }

    for attempt in 0..=RETRY_DELAYS_MS.len() {
        match fs::rename(&abs_old, &abs_new) {
            Ok(()) => {
                if let Some(sc) = scope {
                    let _ = sc.authorize_file(&abs_new);
                }
                return Ok(abs_new);
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                return Err(SecurityError::new(
                    ErrorCode::NotFound,
                    format!("Tệp gốc không còn tồn tại: {}", abs_old.display()),
                ))
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                return Err(SecurityError::new(
                    ErrorCode::AlreadyExists,
                    format!("Tệp đích đã tồn tại: {new_name}"),
                ))
            }
            Err(err) if is_sharing_or_lock_io_error(&err) && attempt < RETRY_DELAYS_MS.len() => {
                thread::sleep(Duration::from_millis(RETRY_DELAYS_MS[attempt]));
            }
            Err(err) if is_sharing_or_lock_io_error(&err) => {
                return Err(SecurityError::new(
                    ErrorCode::FileLocked,
                    format!(
                        "Tệp đang được sử dụng bởi tiến trình khác: {}",
                        abs_old
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or_default()
                    ),
                ))
            }
            Err(err) => {
                return Err(SecurityError::new(
                    ErrorCode::PermissionDenied,
                    format!("Hệ điều hành từ chối đổi tên tệp: {err}"),
                ))
            }
        }
    }

    Err(SecurityError::new(
        ErrorCode::FileLocked,
        "Tệp đang bị khóa bởi ứng dụng khác.",
    ))
}

/// Reveal and select `file_path` in Windows Explorer via the native Shell COM API
/// (`ILCreateFromPathW` + `SHOpenFolderAndSelectItems`), never concatenating shell strings.
pub fn open_in_explorer_safely(file_path: &Path) -> Result<(), SecurityError> {
    let abs_path = validate_path(&file_path.to_string_lossy(), false)?;
    if !abs_path.exists() {
        return Err(SecurityError::new(
            ErrorCode::NotFound,
            format!("Tệp không tồn tại trên hệ thống: {}", abs_path.display()),
        ));
    }

    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
        };
        use windows_sys::Win32::UI::Shell::{
            ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems,
        };

        let wide: Vec<u16> = abs_path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        // SAFETY: Standard Win32 COM initialization paired with `CoUninitialize`, and `ILCreateFromPathW`
        // paired with `ILFree` on a valid null-terminated UTF-16 path.
        unsafe {
            let co_hr = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
            let pidl = ILCreateFromPathW(wide.as_ptr());
            let mut opened = false;
            if !pidl.is_null() {
                let hr = SHOpenFolderAndSelectItems(pidl, 0, std::ptr::null(), 0);
                if hr >= 0 {
                    opened = true;
                }
                ILFree(pidl);
            }
            if co_hr == 0 || co_hr == 1 {
                CoUninitialize();
            }
            if opened {
                return Ok(());
            }
        }

        // Safe argument-array fallback (`shell=False` equivalent)
        Command::new("explorer.exe")
            .arg(format!("/select,{}", abs_path.display()))
            .spawn()
            .map_err(|e| {
                SecurityError::new(
                    ErrorCode::InvalidPath,
                    format!("Không thể mở Windows Explorer: {e}"),
                )
            })?;
        Ok(())
    }

    #[cfg(not(windows))]
    {
        let _ = abs_path;
        Ok(())
    }
}

#[cfg(windows)]
fn reg_set_sz(subkey: &str, value_name: &str, value_data: &str) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE,
        REG_OPTION_NON_VOLATILE, REG_SZ,
    };

    let sub_w: Vec<u16> = std::ffi::OsStr::new(subkey)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let val_name_w: Vec<u16> = std::ffi::OsStr::new(value_name)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let data_w: Vec<u16> = std::ffi::OsStr::new(value_data)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    // SAFETY: Valid UTF-16 buffers passed to `RegCreateKeyExW` and `RegSetValueExW` under `HKEY_CURRENT_USER`,
    // closing `hkey` before returning.
    unsafe {
        let mut hkey: HKEY = std::ptr::null_mut();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            sub_w.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        );
        if status != 0 {
            return Err(format!("RegCreateKeyExW failed ({status}) for {subkey}"));
        }

        let name_ptr = if value_name.is_empty() {
            std::ptr::null()
        } else {
            val_name_w.as_ptr()
        };
        let byte_len = (data_w.len() * std::mem::size_of::<u16>()) as u32;
        let set_status = RegSetValueExW(
            hkey,
            name_ptr,
            0,
            REG_SZ,
            data_w.as_ptr() as *const u8,
            byte_len,
        );
        RegCloseKey(hkey);
        if set_status != 0 {
            return Err(format!("RegSetValueExW failed ({set_status}) for {subkey}"));
        }
    }
    Ok(())
}

#[cfg(windows)]
fn reg_set_none(subkey: &str, value_name: &str) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE,
        REG_NONE, REG_OPTION_NON_VOLATILE,
    };

    let sub_w: Vec<u16> = std::ffi::OsStr::new(subkey)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let val_name_w: Vec<u16> = std::ffi::OsStr::new(value_name)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    // SAFETY: Valid UTF-16 key/value names passed to `RegCreateKeyExW`/`RegSetValueExW`, key closed before return.
    unsafe {
        let mut hkey: HKEY = std::ptr::null_mut();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            sub_w.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        );
        if status != 0 {
            return Err(format!("RegCreateKeyExW failed ({status}) for {subkey}"));
        }
        let set_status = RegSetValueExW(hkey, val_name_w.as_ptr(), 0, REG_NONE, std::ptr::null(), 0);
        RegCloseKey(hkey);
        if set_status != 0 {
            return Err(format!("RegSetValueExW failed ({set_status}) for {subkey}"));
        }
    }
    Ok(())
}

/// Register Fluent Media Player in Windows Explorer `Open With` (`HKCU`, no Administrator privileges required).
/// Skipped in Portable mode so portable runs leave zero Registry footprint.
pub fn register_windows_open_with(exe_path: &Path, icon_path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

        let exe_str = exe_path.to_string_lossy();
        let cmd = format!("\"{exe_str}\" \"%1\"");
        let icon_target = if icon_path.exists() {
            icon_path.to_string_lossy().to_string()
        } else {
            exe_str.to_string()
        };
        let icon_spec = format!("\"{icon_target}\",0");

        let app_id = "FluentMediaPlayer.exe";
        let prog_id = "FluentMediaPlayer.Video";
        let app_key = format!(r"Software\Classes\Applications\{app_id}");

        reg_set_sz(&app_key, "FriendlyAppName", "Fluent Media Player")?;
        reg_set_sz(&format!(r"{app_key}\shell\open\command"), "", &cmd)?;
        reg_set_sz(&format!(r"{app_key}\DefaultIcon"), "", &icon_spec)?;

        for ext in VALID_VIDEO_EXTENSIONS {
            reg_set_sz(&format!(r"{app_key}\SupportedTypes"), ext, "")?;
        }

        let prog_key = format!(r"Software\Classes\{prog_id}");
        reg_set_sz(&prog_key, "", "Tệp Video - Fluent Media Player")?;
        reg_set_sz(&prog_key, "FriendlyTypeName", "Video File")?;
        reg_set_sz(&format!(r"{prog_key}\shell\open\command"), "", &cmd)?;
        reg_set_sz(&format!(r"{prog_key}\DefaultIcon"), "", &icon_spec)?;

        for ext in VALID_VIDEO_EXTENSIONS {
            let _ = reg_set_sz(
                &format!(r"Software\Classes\{ext}\OpenWithList\{app_id}"),
                "",
                "",
            );
            let _ = reg_set_none(&format!(r"Software\Classes\{ext}\OpenWithProgids"), prog_id);
            let _ = reg_set_sz(
                &format!(r"Software\Classes\SystemFileAssociations\{ext}\OpenWithList\{app_id}"),
                "",
                "",
            );
        }

        let _ = reg_set_sz(
            &format!(r"Software\Classes\SystemFileAssociations\video\OpenWithList\{app_id}"),
            "",
            "",
        );

        let cap_path = r"Software\FluentMediaPlayer\Capabilities";
        reg_set_sz(cap_path, "ApplicationName", "Fluent Media Player")?;
        reg_set_sz(
            cap_path,
            "ApplicationDescription",
            "Trình phát video hiện đại chất lượng cao",
        )?;
        for ext in VALID_VIDEO_EXTENSIONS {
            reg_set_sz(&format!(r"{cap_path}\FileAssociations"), ext, prog_id)?;
        }
        reg_set_sz(
            r"Software\RegisteredApplications",
            "FluentMediaPlayer",
            cap_path,
        )?;

        let aumid_path = r"Software\Classes\AppUserModelId\FluentMediaPlayer.App.1.0";
        reg_set_sz(aumid_path, "DisplayName", "Fluent Media Player")?;
        reg_set_sz(aumid_path, "IconUri", &icon_target)?;
        reg_set_sz(aumid_path, "IconBackgroundColor", "0")?;

        // SAFETY: Notifies Windows Shell that file associations changed (`SHCNF_IDLIST` with null pointers).
        unsafe {
            SHChangeNotify(
                SHCNE_ASSOCCHANGED as i32,
                SHCNF_IDLIST,
                std::ptr::null(),
                std::ptr::null(),
            );
        }
        Ok(())
    }

    #[cfg(not(windows))]
    {
        let _ = (exe_path, icon_path);
        Ok(())
    }
}

/// Events delivered from secondary application launches over the Single-Instance Named Pipe.
#[derive(Debug, Clone)]
pub enum IpcEvent {
    ActivateOnly,
    OpenVideo(PathBuf),
}

fn user_scoped_pipe_name() -> String {
    let user = std::env::var("USERNAME")
        .unwrap_or_else(|_| "default".to_string())
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
        .collect::<String>();
    format!(r"\\.\pipe\{IPC_PIPE_BASE_NAME}_{user}")
}

/// Try forwarding an optional video path to an already-running primary instance.
/// Returns `true` if a running primary instance accepted the connection.
pub fn try_forward_to_running_instance(video_target: Option<&Path>) -> bool {
    let pipe_path = user_scoped_pipe_name();
    let Ok(mut pipe) = OpenOptions::new().write(true).open(&pipe_path) else {
        return false;
    };

    use std::io::Write;
    let payload = match video_target {
        Some(p) => p.to_string_lossy().into_owned(),
        None => String::new(),
    };
    let _ = pipe.write_all(payload.as_bytes());
    let _ = pipe.flush();
    true
}

/// Start a background Named Pipe listener scoped to the current Windows user for Single-Instance activation.
pub fn spawn_single_instance_listener(
    on_wake: Box<dyn Fn() + Send + Sync + 'static>,
) -> Option<Receiver<IpcEvent>> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{ReadFile, PIPE_ACCESS_INBOUND};
        use windows_sys::Win32::System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
            PIPE_TYPE_BYTE, PIPE_WAIT,
        };

        let pipe_name = user_scoped_pipe_name();
        let wide_name: Vec<u16> = std::ffi::OsStr::new(&pipe_name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("fmp-ipc-server".to_string())
            .spawn(move || loop {
                // SAFETY: Creates an inbound byte-mode Win32 Named Pipe with a valid null-terminated UTF-16 name,
                // reads up to 4096 bytes per client connection, and closes the handle before looping.
                unsafe {
                    let h_pipe = CreateNamedPipeW(
                        wide_name.as_ptr(),
                        PIPE_ACCESS_INBOUND,
                        PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                        4,
                        0,
                        4096,
                        500,
                        std::ptr::null(),
                    );
                    if h_pipe == INVALID_HANDLE_VALUE || h_pipe.is_null() {
                        break;
                    }

                    let connected = ConnectNamedPipe(h_pipe, std::ptr::null_mut());
                    let last_err = windows_sys::Win32::Foundation::GetLastError();
                    // ERROR_PIPE_CONNECTED == 535
                    if connected != 0 || last_err == 535 {
                        let mut buf = [0u8; 4096];
                        let mut bytes_read = 0u32;
                        let ok = ReadFile(
                            h_pipe,
                            buf.as_mut_ptr(),
                            buf.len() as u32,
                            &mut bytes_read,
                            std::ptr::null_mut(),
                        );
                        let event = if ok != 0 && bytes_read > 0 {
                            match validate_ipc_payload(
                                &buf[..bytes_read as usize],
                                VALID_VIDEO_EXTENSIONS,
                                4096,
                            ) {
                                Some(valid_path) => IpcEvent::OpenVideo(valid_path),
                                None => IpcEvent::ActivateOnly,
                            }
                        } else {
                            IpcEvent::ActivateOnly
                        };

                        if tx.send(event).is_err() {
                            DisconnectNamedPipe(h_pipe);
                            CloseHandle(h_pipe);
                            break;
                        }
                        on_wake();
                    }

                    DisconnectNamedPipe(h_pipe);
                    CloseHandle(h_pipe);
                }
            })
            .ok()?;

        Some(rx)
    }

    #[cfg(not(windows))]
    {
        let _ = on_wake;
        None
    }
}
