use std::env;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use super::path_guard::{
    is_path_contained, is_reparse_point_or_symlink, resolve_real_clean_path, validate_video_path,
    ErrorCode, SecurityError,
};
use crate::utils::normalize_path_key;

const DISGUISED_BINARY_HEADERS: &[&[u8]] = &[
    b"MZ",      // Windows PE/DOS Executable
    b"\x7fELF", // Linux ELF Executable
    b"#!",      // Shebang script
];

const DISGUISED_TEXT_PREFIXES: &[&[u8]] = &[
    b"@echo",
    b"<?php",
    b"<!doctype",
    b"<html",
    b"<script",
];

const BIDI_CONTROL_CHARS: &[char] = &[
    '\u{200E}', '\u{200F}', '\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}', '\u{202E}', '\u{2066}',
    '\u{2067}', '\u{2068}', '\u{2069}',
];

/// Hardened offline libVLC initialization arguments (no network metadata, no Lua scripts, no title overlay).
pub fn get_safe_vlc_args() -> Vec<&'static str> {
    vec![
        "--quiet",
        "--no-video-title-show",
        "--no-metadata-network-access",
        "--no-lua",
        "--no-osd",
    ]
}

/// Inspect file existence, non-zero size, and first 64 bytes to block disguised executables or scripts.
pub fn check_disguised_or_invalid_media(file_path: &Path) -> Result<(), SecurityError> {
    if !file_path.exists() {
        return Err(SecurityError::new(
            ErrorCode::NotFound,
            "Tệp không tồn tại trên hệ thống.",
        ));
    }
    if !file_path.is_file() {
        return Err(SecurityError::new(
            ErrorCode::InvalidPath,
            "Đường dẫn không phải là tệp media thường.",
        ));
    }

    let meta = fs::metadata(file_path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::PermissionDenied {
            SecurityError::new(ErrorCode::PermissionDenied, "Không đủ quyền đọc tệp media.")
        } else {
            SecurityError::new(ErrorCode::InvalidPath, format!("Không thể đọc tệp media: {err}"))
        }
    })?;

    if meta.len() == 0 {
        return Err(SecurityError::new(
            ErrorCode::InvalidPath,
            "Tệp video bị rỗng (0 byte).",
        ));
    }

    let mut file = File::open(file_path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::PermissionDenied {
            SecurityError::new(ErrorCode::PermissionDenied, "Không đủ quyền đọc tệp media.")
        } else {
            SecurityError::new(ErrorCode::InvalidPath, format!("Không thể mở tệp media: {err}"))
        }
    })?;

    let mut head = [0u8; 64];
    let n = file.read(&mut head).map_err(|err| {
        SecurityError::new(
            ErrorCode::InvalidPath,
            format!("Không thể đọc dữ liệu đầu tệp media: {err}"),
        )
    })?;

    if n == 0 {
        return Err(SecurityError::new(
            ErrorCode::InvalidPath,
            "Không thể đọc dữ liệu đầu tệp media.",
        ));
    }

    let slice = &head[..n];
    for sig in DISGUISED_BINARY_HEADERS {
        if slice.starts_with(sig) {
            return Err(SecurityError::new(
                ErrorCode::InvalidPath,
                "Phát hiện tệp thực thi hoặc script giả mạo định dạng video.",
            ));
        }
    }

    let trimmed_ascii: Vec<u8> = slice
        .iter()
        .copied()
        .skip_while(|b| b.is_ascii_whitespace())
        .map(|b| b.to_ascii_lowercase())
        .collect();

    for sig in DISGUISED_TEXT_PREFIXES {
        if trimmed_ascii.starts_with(sig) {
            return Err(SecurityError::new(
                ErrorCode::InvalidPath,
                "Phát hiện nội dung web/script không phải tệp media hợp lệ.",
            ));
        }
    }

    Ok(())
}

/// Complete media input check before passing a file to libVLC, thumbnail worker, or FFprobe.
pub fn validate_media_input(raw_path: &str, valid_extensions: &[&str]) -> Result<PathBuf, SecurityError> {
    let abs_path = validate_video_path(raw_path, valid_extensions)?;
    check_disguised_or_invalid_media(&abs_path)?;
    Ok(abs_path)
}

/// Search `PATH` for `ffprobe.exe` while strictly excluding `.` and the current working directory
/// to prevent binary hijacking from untrusted media folders.
pub fn find_safe_ffprobe() -> Option<PathBuf> {
    let raw_path = env::var_os("PATH")?;
    let cwd_norm = env::current_dir()
        .ok()
        .and_then(|c| resolve_real_clean_path(&c))
        .map(|p| normalize_path_key(&p));

    let exe_name = if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" };

    for dir in env::split_paths(&raw_path) {
        let dir_str = dir.to_string_lossy();
        let trimmed = dir_str.trim().trim_matches('"');
        if trimmed.is_empty() || matches!(trimmed, "." | r".\" | "./") {
            continue;
        }
        let Some(real_dir) = resolve_real_clean_path(Path::new(trimmed)) else {
            continue;
        };
        if !real_dir.is_dir() {
            continue;
        }
        if let Some(ref cwd) = cwd_norm {
            if &normalize_path_key(&real_dir) == cwd {
                continue;
            }
        }
        let cand = real_dir.join(exe_name);
        if cand.is_file() && !is_reparse_point_or_symlink(&cand) {
            return Some(cand);
        }
    }
    None
}

/// Execute `ffprobe` safely without a shell, with bounded probe size, execution timeout, and 2 MB output cap.
pub fn run_ffprobe_safely(
    file_path: &Path,
    ffprobe_bin: &Path,
    timeout: Duration,
    max_output_bytes: usize,
) -> Option<serde_json::Value> {
    if !ffprobe_bin.is_file() {
        return None;
    }

    let mut cmd = Command::new(ffprobe_bin);
    cmd.args([
        "-v",
        "error",
        "-probesize",
        "5000000",
        "-analyzeduration",
        "5000000",
        "-print_format",
        "json",
        "-show_format",
        "-show_streams",
        "-i",
    ])
    .arg(file_path)
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn().ok()?;
    let stdout_pipe = child.stdout.take()?;

    // Read stdout on a bounded helper thread so large outputs cannot deadlock the pipe
    let reader_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout_pipe
            .take((max_output_bytes + 1) as u64)
            .read_to_end(&mut buf);
        buf
    });

    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    let _ = reader_handle.join();
                    return None;
                }
                break;
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = reader_handle.join();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                let _ = child.kill();
                return None;
            }
        }
    }

    let out = reader_handle.join().ok()?;
    if out.is_empty() || out.len() > max_output_bytes {
        return None;
    }

    let parsed: serde_json::Value = serde_json::from_slice(&out).ok()?;
    if parsed.is_object() {
        Some(parsed)
    } else {
        None
    }
}

/// Sanitize untrusted media metadata strings before rendering in UI labels:
/// strips ASCII control chars and Unicode BiDi override characters, collapses whitespace, and caps length.
pub fn sanitize_metadata_text(raw: &str, max_len: usize, default: &str) -> String {
    if raw.is_empty() {
        return default.to_string();
    }

    let mut cleaned = String::with_capacity(raw.len());
    let mut prev_space = true;

    for ch in raw.chars() {
        let is_bad = (ch as u32) < 32 || (ch as u32) == 127 || BIDI_CONTROL_CHARS.contains(&ch);
        let mapped = if is_bad || ch.is_whitespace() { ' ' } else { ch };
        if mapped == ' ' {
            if !prev_space {
                cleaned.push(' ');
                prev_space = true;
            }
        } else {
            cleaned.push(mapped);
            prev_space = false;
        }
    }

    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return default.to_string();
    }

    let char_count = trimmed.chars().count();
    if char_count > max_len && max_len > 3 {
        let prefix: String = trimmed.chars().take(max_len - 3).collect();
        format!("{}...", prefix.trim_end())
    } else {
        trimmed.to_string()
    }
}

/// Compute deterministic 24-hex SHA-256 thumbnail cache path strictly contained inside `cache_dir`.
/// Matches Python's `get_safe_thumbnail_path` so existing cached `.jpg` thumbnails remain valid.
pub fn get_safe_thumbnail_path(video_path: &Path, cache_dir: &Path) -> Result<PathBuf, SecurityError> {
    fs::create_dir_all(cache_dir).map_err(|e| {
        SecurityError::new(
            ErrorCode::PermissionDenied,
            format!("Không thể tạo thư mục cache thumbnail: {e}"),
        )
    })?;

    let norm_video = normalize_path_key(video_path);
    let mut hasher = Sha256::new();
    hasher.update(norm_video.as_bytes());
    let full_hex = format!("{:x}", hasher.finalize());
    let short_hex = &full_hex[..24];

    let thumb_path = cache_dir.join(format!("{short_hex}.jpg"));
    if !is_path_contained(&thumb_path, cache_dir) {
        return Err(SecurityError::new(
            ErrorCode::Traversal,
            "Đường dẫn thumbnail vượt khỏi thư mục cache cho phép.",
        ));
    }

    Ok(thumb_path)
}
