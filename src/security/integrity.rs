use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::path_guard::{is_path_contained, is_reparse_point_or_symlink, validate_video_path};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrityManifest {
    pub schema_version: u32,
    pub generated_utc: String,
    pub files: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default)]
pub struct IntegrityReport {
    pub ok: bool,
    pub warnings: Vec<String>,
    pub checked: usize,
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Verify that `path` exists, is a regular file, is NOT a symlink/reparse point,
/// and resolves strictly within `base_dir`.
pub fn verify_contained_file(path: &Path, base_dir: &Path) -> bool {
    if path.as_os_str().is_empty() || base_dir.as_os_str().is_empty() {
        return false;
    }
    if !path.is_file() {
        return false;
    }
    if is_reparse_point_or_symlink(path) {
        return false;
    }
    is_path_contained(path, base_dir)
}

/// Generate `integrity_manifest.json` with SHA-256 hashes of core runtime artifacts.
pub fn generate_integrity_manifest(dist_dir: &Path, output_path: &Path) -> std::io::Result<PathBuf> {
    let candidates = [
        "FluentMediaPlayer.exe",
        "vlc/libvlc.dll",
        "vlc/libvlccore.dll",
        "assets/logo.ico",
    ];

    let mut files = BTreeMap::new();
    for rel in candidates {
        let full = dist_dir.join(rel);
        if verify_contained_file(&full, dist_dir) {
            files.insert(rel.to_string(), sha256_file(&full)?);
        }
    }

    let manifest = IntegrityManifest {
        schema_version: 1,
        generated_utc: Utc::now().format("%Y-%m-%d %H:%M:%S UTC").to_string(),
        files,
    };

    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp_path = output_path.with_extension("json.tmp");
    let json_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    fs::write(&tmp_path, json_bytes)?;
    fs::rename(&tmp_path, output_path)?;
    Ok(output_path.to_path_buf())
}

/// Verify core runtime DLLs, icon assets, and `integrity_manifest.json` (when packaged) without blocking dev runs.
pub fn verify_runtime_integrity(base_dir: &Path) -> IntegrityReport {
    let mut warnings = Vec::new();
    let mut checked = 0usize;

    let package_root = if base_dir
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case("_internal"))
        .unwrap_or(false)
    {
        base_dir.parent().unwrap_or(base_dir)
    } else {
        base_dir
    };

    let vlc_dir = base_dir.join("vlc");
    if vlc_dir.is_dir() {
        for dll_name in ["libvlc.dll", "libvlccore.dll"] {
            let dll_path = vlc_dir.join(dll_name);
            if dll_path.exists() {
                checked += 1;
                if !verify_contained_file(&dll_path, &vlc_dir) {
                    warnings.push(format!(
                        "Tệp thư viện không hợp lệ hoặc là liên kết ngoài phạm vi: {dll_name}"
                    ));
                }
            }
        }
    }

    let ico_path = base_dir.join("assets").join("logo.ico");
    if ico_path.exists() {
        checked += 1;
        if !verify_contained_file(&ico_path, base_dir) {
            warnings.push("Tài nguyên assets/logo.ico không vượt qua kiểm tra containment.".to_string());
        }
    }

    let manifest_path = base_dir.join("integrity_manifest.json");
    if manifest_path.is_file() && verify_contained_file(&manifest_path, base_dir) {
        match fs::read_to_string(&manifest_path)
            .ok()
            .and_then(|s| serde_json::from_str::<IntegrityManifest>(&s).ok())
        {
            Some(manifest) => {
                for (rel_path, expected_hash) in manifest.files {
                    let target = package_root.join(&rel_path);
                    checked += 1;
                    if !verify_contained_file(&target, package_root) {
                        warnings.push(format!("Thiếu hoặc sai phạm vi tệp bắt buộc: {rel_path}"));
                        continue;
                    }
                    match sha256_file(&target) {
                        Ok(actual) if actual.eq_ignore_ascii_case(expected_hash.trim()) => {}
                        Ok(_) => warnings.push(format!(
                            "SHA-256 không khớp cho thành phần cốt lõi: {rel_path}"
                        )),
                        Err(e) => warnings.push(format!("Không thể băm {rel_path}: {e}")),
                    }
                }
            }
            None => warnings.push("Không thể đọc hoặc phân tích integrity_manifest.json.".to_string()),
        }
    }

    IntegrityReport {
        ok: warnings.is_empty(),
        warnings,
        checked,
    }
}

/// Validate raw bytes received over Single-Instance Named Pipe IPC.
pub fn validate_ipc_payload(
    raw_bytes: &[u8],
    valid_extensions: &[&str],
    max_bytes: usize,
) -> Option<PathBuf> {
    if raw_bytes.is_empty() || raw_bytes.len() > max_bytes {
        return None;
    }
    let text = std::str::from_utf8(raw_bytes).ok()?.trim();
    if text.is_empty() {
        return None;
    }
    let cleaned = text.trim_matches(|c| c == '"' || c == '\'');
    validate_video_path(cleaned, valid_extensions).ok()
}
