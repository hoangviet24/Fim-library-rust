use std::env;
use std::fs;
use std::path::Path;

use super::path_guard::{is_path_contained, is_reparse_point_or_symlink};
use crate::utils::lexical_clean_abspath;

const APP_OWNED_FILE_PREFIXES: &[&str] = &["library.db", "video_history.json"];

#[derive(Debug, Clone, Default)]
pub struct ClearDataReport {
    pub removed: Vec<String>,
    pub errors: Vec<String>,
}

fn replace_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() || haystack.len() < needle.len() {
        return haystack.to_string();
    }
    let lower_hay = haystack.to_ascii_lowercase();
    let lower_needle = needle.to_ascii_lowercase();
    if lower_hay.len() != haystack.len() || lower_needle.len() != needle.len() {
        // Safe fallback when non-ASCII characters appear in Windows username
        return if haystack.contains(needle) {
            haystack.replace(needle, replacement)
        } else {
            haystack.to_string()
        };
    }

    let mut result = String::with_capacity(haystack.len());
    let mut last_end = 0usize;
    for (idx, _) in lower_hay.match_indices(&lower_needle) {
        result.push_str(&haystack[last_end..idx]);
        result.push_str(replacement);
        last_end = idx + needle.len();
    }
    result.push_str(&haystack[last_end..]);
    result
}

/// Redact `%USERPROFILE%` from logs and user-facing diagnostic strings.
pub fn sanitize_for_log(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }

    let mut out = text.to_string();
    if let Ok(profile) = env::var("USERPROFILE") {
        let trimmed = profile.trim();
        if trimmed.len() > 3 {
            let norm = trimmed.replace('/', r"\");
            let fwd = norm.replace('\\', "/");
            out = replace_case_insensitive(&out, &norm, "%USERPROFILE%");
            out = replace_case_insensitive(&out, &fwd, "%USERPROFILE%");
        }
    }
    out
}

/// Check whether the current process is running with elevated Administrator privileges.
pub fn is_running_as_admin() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::IsUserAnAdmin;
        // SAFETY: `IsUserAnAdmin` takes no arguments and returns a Win32 BOOL.
        unsafe { IsUserAnAdmin() != 0 }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Probe directory writability via a short-lived temporary file without altering Windows ACLs.
pub fn is_directory_writable(path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    let probe = path.join(format!(
        ".write_test_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    match fs::write(&probe, b"probe") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Remove only application-owned files/directories (`library.db*`, `video_history.json*`,
/// `thumb_cache/`, `backups/`, `*.tmp`) inside `user_data_dir`, never following symlinks or touching user videos.
pub fn clear_application_data(user_data_dir: &Path, include_backups: bool) -> ClearDataReport {
    let mut report = ClearDataReport::default();
    if !user_data_dir.is_dir() {
        return report;
    }

    let abs_dir = lexical_clean_abspath(user_data_dir);
    if is_reparse_point_or_symlink(&abs_dir) {
        report
            .errors
            .push("Thư mục dữ liệu là liên kết symlink/reparse point; từ chối xóa hàng loạt.".to_string());
        return report;
    }

    let entries = match fs::read_dir(&abs_dir) {
        Ok(it) => it,
        Err(e) => {
            report.errors.push(format!("Không thể đọc thư mục dữ liệu: {e}"));
            return report;
        }
    };

    for entry_res in entries {
        let Ok(entry) = entry_res else { continue };
        let name = entry.file_name().to_string_lossy().to_string();
        let low = name.to_ascii_lowercase();
        let full = entry.path();

        let is_app_dir = low == "thumb_cache" || (include_backups && low == "backups");
        let is_app_file = APP_OWNED_FILE_PREFIXES
            .iter()
            .any(|p| low.starts_with(p))
            || low.ends_with(".tmp");

        if !(is_app_dir || is_app_file) {
            continue;
        }

        if is_reparse_point_or_symlink(&full) {
            let res = if full.is_dir() {
                fs::remove_dir(&full)
            } else {
                fs::remove_file(&full)
            };
            match res {
                Ok(()) => report.removed.push(name),
                Err(e) => report.errors.push(format!("{name}: {e}")),
            }
            continue;
        }

        if !is_path_contained(&full, &abs_dir) {
            report
                .errors
                .push(format!("Bỏ qua mục vượt khỏi phạm vi user_data_dir: {name}"));
            continue;
        }

        let res = if full.is_dir() && is_app_dir {
            fs::remove_dir_all(&full)
        } else if full.is_file() && is_app_file {
            fs::remove_file(&full)
        } else {
            Ok(())
        };

        match res {
            Ok(()) => report.removed.push(name),
            Err(e) => report.errors.push(format!("{name}: {e}")),
        }
    }

    report
}
