use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

use crate::utils::{lexical_clean_abspath, normalize_path_key, strip_verbatim_prefix};

const INVALID_FILENAME_CHARS: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    InvalidPath,
    Traversal,
    ReservedName,
    NotFound,
    PermissionDenied,
    Symlink,
    OutsideScope,
    FileLocked,
    AlreadyExists,
    RecycleFailed,
}

#[derive(Debug, Clone, Error)]
#[error("{message}")]
pub struct SecurityError {
    pub code: ErrorCode,
    pub message: String,
}

impl SecurityError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

fn has_control_chars(text: &str) -> bool {
    text.chars().any(|ch| (ch as u32) < 32 || (ch as u32) == 127)
}

fn is_reserved_windows_stem(stem: &str) -> bool {
    let upper = stem.to_ascii_uppercase();
    WINDOWS_RESERVED_NAMES.contains(&upper.as_str())
}

/// Detect symbolic links, NTFS directory junctions, and mount/reparse points.
pub fn is_reparse_point_or_symlink(path: &Path) -> bool {
    if path.as_os_str().is_empty() {
        return false;
    }

    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return true;
        }
    }

    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT, INVALID_FILE_ATTRIBUTES,
        };

        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        // SAFETY: `wide` is a valid null-terminated UTF-16 buffer whose lifetime spans the FFI call.
        let attrs = unsafe { GetFileAttributesW(wide.as_ptr()) };
        if attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }

    false
}

/// Validate and lexically normalize a Windows filesystem path.
/// Blocks empty paths, control characters, Win32 device prefixes (`\\.\`, `\\?\`),
/// UNC paths (unless `allow_unc` is true), NTFS Alternate Data Streams (`:`),
/// parent traversal (`..`), reserved device names, and trailing dots/spaces.
pub fn validate_path(raw_path: &str, allow_unc: bool) -> Result<PathBuf, SecurityError> {
    let cleaned = raw_path.trim_matches(|c| c == '"' || c == '\'');
    if cleaned.trim().is_empty() {
        return Err(SecurityError::new(
            ErrorCode::InvalidPath,
            "Đường dẫn tệp trống hoặc không hợp lệ.",
        ));
    }

    if has_control_chars(cleaned) {
        return Err(SecurityError::new(
            ErrorCode::InvalidPath,
            "Đường dẫn chứa ký tự điều khiển không hợp lệ.",
        ));
    }

    let fwd = cleaned.replace('\\', "/");
    if fwd.starts_with("//./") || fwd.starts_with("//?/") || fwd == "//." || fwd == "//?" {
        return Err(SecurityError::new(
            ErrorCode::InvalidPath,
            r"Không cho phép truy cập đường dẫn thiết bị Windows (\\.\ hoặc \\?\).",
        ));
    }

    if fwd.starts_with("//") {
        if !allow_unc {
            return Err(SecurityError::new(
                ErrorCode::InvalidPath,
                "Không cho phép tự động mở đường dẫn mạng UNC.",
            ));
        }
    } else {
        let bytes = cleaned.as_bytes();
        let without_drive = if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            &cleaned[2..]
        } else {
            cleaned
        };
        if without_drive.contains(':') {
            return Err(SecurityError::new(
                ErrorCode::InvalidPath,
                "Đường dẫn chứa NTFS Alternate Data Stream (:) không hợp lệ.",
            ));
        }
    }

    let raw_parts: Vec<&str> = cleaned
        .split(|c| c == '\\' || c == '/')
        .filter(|s| !s.is_empty())
        .collect();

    for (idx, seg) in raw_parts.iter().enumerate() {
        if *seg == ".." {
            return Err(SecurityError::new(
                ErrorCode::Traversal,
                "Phát hiện ký tự điều hướng thư mục cha ('..') không an toàn.",
            ));
        }
        if *seg == "." && raw_parts.len() > 1 {
            continue;
        }
        if idx == 0 && seg.len() == 2 && seg.as_bytes()[0].is_ascii_alphabetic() && seg.as_bytes()[1] == b':' {
            continue;
        }
        if idx == 0 && fwd.starts_with("//") {
            continue;
        }

        if seg.chars().any(|ch| INVALID_FILENAME_CHARS.contains(&ch)) {
            return Err(SecurityError::new(
                ErrorCode::InvalidPath,
                format!("Thành phần đường dẫn chứa ký tự không hợp lệ: '{seg}'"),
            ));
        }
        if *seg != "." && (seg.ends_with('.') || seg.ends_with(' ')) {
            return Err(SecurityError::new(
                ErrorCode::InvalidPath,
                format!("Tên tệp/thư mục kết thúc bằng dấu chấm hoặc khoảng trắng không hợp lệ: '{seg}'"),
            ));
        }

        let stem = seg.split('.').next().unwrap_or("");
        if is_reserved_windows_stem(stem) {
            return Err(SecurityError::new(
                ErrorCode::ReservedName,
                format!("Tên dành riêng của Windows không được phép sử dụng: '{seg}'"),
            ));
        }
    }

    Ok(lexical_clean_abspath(Path::new(cleaned)))
}

pub fn validate_directory_path(raw_path: &str) -> Result<PathBuf, SecurityError> {
    let abs_dir = validate_path(raw_path, false)?;
    if !abs_dir.exists() {
        return Err(SecurityError::new(
            ErrorCode::NotFound,
            format!("Thư mục không tồn tại: {}", abs_dir.display()),
        ));
    }
    if !abs_dir.is_dir() {
        return Err(SecurityError::new(
            ErrorCode::InvalidPath,
            format!("Đường dẫn không phải là thư mục: {}", abs_dir.display()),
        ));
    }
    match fs::read_dir(&abs_dir) {
        Ok(_) => Ok(abs_dir),
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => Err(SecurityError::new(
            ErrorCode::PermissionDenied,
            format!("Không đủ quyền đọc thư mục: {}", abs_dir.display()),
        )),
        Err(err) => Err(SecurityError::new(
            ErrorCode::InvalidPath,
            format!("Không thể truy cập thư mục: {err}"),
        )),
    }
}

pub fn validate_video_path(raw_path: &str, valid_extensions: &[&str]) -> Result<PathBuf, SecurityError> {
    let abs_file = validate_path(raw_path, false)?;
    if !abs_file.exists() {
        return Err(SecurityError::new(
            ErrorCode::NotFound,
            format!("Tệp video không tồn tại: {}", abs_file.display()),
        ));
    }
    if !abs_file.is_file() {
        return Err(SecurityError::new(
            ErrorCode::InvalidPath,
            format!("Đường dẫn không phải là tệp hợp lệ: {}", abs_file.display()),
        ));
    }
    if !valid_extensions.is_empty() {
        let lower_name = abs_file
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !valid_extensions.iter().any(|ext| lower_name.ends_with(&ext.to_ascii_lowercase())) {
            return Err(SecurityError::new(
                ErrorCode::InvalidPath,
                format!("Định dạng tệp không được hỗ trợ: {lower_name}"),
            ));
        }
    }
    Ok(abs_file)
}

pub fn validate_new_filename(new_raw: &str, required_ext: &str) -> Result<String, SecurityError> {
    let name = new_raw.trim();
    if name.is_empty() {
        return Err(SecurityError::new(
            ErrorCode::InvalidPath,
            "Tên tệp mới không được để trống.",
        ));
    }
    if has_control_chars(name) {
        return Err(SecurityError::new(
            ErrorCode::InvalidPath,
            "Tên tệp chứa ký tự điều khiển không hợp lệ.",
        ));
    }
    if name.contains('/') || name.contains('\\') || name.contains("..") {
        return Err(SecurityError::new(
            ErrorCode::Traversal,
            "Tên tệp không được chứa ký tự đường dẫn ('/', '\\' hoặc '..').",
        ));
    }
    if name.contains(':') {
        return Err(SecurityError::new(
            ErrorCode::InvalidPath,
            "Tên tệp không được chứa ký tự ':'.",
        ));
    }
    if name.chars().any(|ch| INVALID_FILENAME_CHARS.contains(&ch)) {
        return Err(SecurityError::new(
            ErrorCode::InvalidPath,
            "Tên tệp chứa ký tự không được phép trên Windows.",
        ));
    }

    let ext = if required_ext.starts_with('.') {
        required_ext.to_string()
    } else {
        format!(".{required_ext}")
    };

    let candidate = if name.to_ascii_lowercase().ends_with(&ext.to_ascii_lowercase()) {
        let stem_part = &name[..name.len() - ext.len()];
        format!("{stem_part}{ext}")
    } else {
        format!("{name}{ext}")
    };

    let stem = &candidate[..candidate.len() - ext.len()];
    if stem.trim().is_empty() || stem.ends_with('.') || stem.ends_with(' ') {
        return Err(SecurityError::new(
            ErrorCode::InvalidPath,
            "Tên tệp không được kết thúc bằng dấu chấm hoặc khoảng trắng trước phần mở rộng.",
        ));
    }

    let device_stem = stem.split('.').next().unwrap_or("");
    if is_reserved_windows_stem(device_stem) {
        return Err(SecurityError::new(
            ErrorCode::ReservedName,
            format!("Không thể đặt tên trùng tên thiết bị dành riêng của Windows: '{stem}'"),
        ));
    }

    if candidate.chars().count() > 240 {
        return Err(SecurityError::new(
            ErrorCode::InvalidPath,
            "Tên tệp quá dài (tối đa 240 ký tự).",
        ));
    }

    Ok(candidate)
}

/// Resolve a path for containment verification: canonicalizes existing paths (or the nearest existing ancestor
/// combined with remaining child components when checking a not-yet-created target like a thumbnail file).
pub fn resolve_real_clean_path(path: &Path) -> Option<PathBuf> {
    if let Ok(canon) = fs::canonicalize(path) {
        return Some(strip_verbatim_prefix(&canon));
    }
    let clean = lexical_clean_abspath(path);
    let parent = clean.parent()?;
    let file_name = clean.file_name()?;
    let canon_parent = fs::canonicalize(parent).ok()?;
    Some(strip_verbatim_prefix(&canon_parent).join(file_name))
}

/// Verify that `target` resolves strictly inside (or equal to) `root_dir` by whole path components.
pub fn is_path_contained(target: &Path, root_dir: &Path) -> bool {
    let Some(real_target) = resolve_real_clean_path(target) else {
        return false;
    };
    let Some(real_root) = resolve_real_clean_path(root_dir) else {
        return false;
    };

    let target_norm = PathBuf::from(normalize_path_key(&real_target));
    let root_norm = PathBuf::from(normalize_path_key(&real_root));
    target_norm.starts_with(&root_norm)
}

/// Tracks directories and files explicitly opened/selected by the user in the active session.
#[derive(Debug, Default, Clone)]
pub struct AuthorizedScope {
    roots: HashSet<PathBuf>,
    explicit_files: HashSet<String>,
}

impl AuthorizedScope {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.roots.clear();
        self.explicit_files.clear();
    }

    pub fn authorize_directory(&mut self, folder_path: &Path) -> Result<PathBuf, SecurityError> {
        let abs_dir = validate_path(&folder_path.to_string_lossy(), false)?;
        self.roots.insert(PathBuf::from(normalize_path_key(&abs_dir)));
        if let Some(real_dir) = resolve_real_clean_path(&abs_dir) {
            self.roots.insert(PathBuf::from(normalize_path_key(&real_dir)));
        }
        Ok(abs_dir)
    }

    pub fn authorize_file(&mut self, file_path: &Path) -> Result<PathBuf, SecurityError> {
        let abs_file = validate_path(&file_path.to_string_lossy(), false)?;
        self.explicit_files.insert(normalize_path_key(&abs_file));
        if let Some(real_file) = resolve_real_clean_path(&abs_file) {
            self.explicit_files.insert(normalize_path_key(&real_file));
        }
        Ok(abs_file)
    }

    pub fn authorize_files(&mut self, paths: &[PathBuf]) {
        for p in paths {
            let _ = self.authorize_file(p);
        }
    }

    pub fn is_within_scope(&self, path: &Path, resolve_symlink: bool) -> bool {
        let abs_key = normalize_path_key(path);
        let mut candidates = vec![abs_key];

        if resolve_symlink {
            let Some(real_p) = resolve_real_clean_path(path) else {
                return false;
            };
            candidates.push(normalize_path_key(&real_p));
        }

        for cand in candidates {
            if self.explicit_files.contains(&cand) {
                continue;
            }
            let cand_pb = PathBuf::from(&cand);
            let matched = self.roots.iter().any(|root| cand_pb.starts_with(root));
            if !matched {
                return false;
            }
        }
        true
    }
}
