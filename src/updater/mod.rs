//! Non-blocking, zero-telemetry GitHub Releases update checker & one-click updater
//! powered by native Windows WinHTTP (TLS 1.3, zero external HTTP crate bloat).

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;

use serde::Deserialize;

use crate::config::{AppConfig, ExecutionMode};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_API_URL: &str =
    "https://api.github.com/repos/hoangviet24/Fim-library-rust/releases";
pub const RELEASES_PAGE_URL: &str =
    "https://github.com/hoangviet24/Fim-library-rust/releases/tag/film";

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub version_label: String,
    pub semver: (u32, u32, u32),
    pub title: String,
    pub notes: String,
    pub html_url: String,
    pub published_at: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size: u64,
}

#[derive(Debug, Clone)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate {
        checked_version: String,
    },
    Available(ReleaseInfo),
    Downloading {
        release: ReleaseInfo,
        downloaded: u64,
        total: u64,
    },
    ReadyToApply {
        release: ReleaseInfo,
        file_path: PathBuf,
    },
    Error(String),
}

enum WorkerMsg {
    CheckResult(Result<Option<ReleaseInfo>, String>),
    DownloadProgress { downloaded: u64, total: u64 },
    DownloadComplete(Result<PathBuf, String>),
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    browser_download_url: String,
}

/// Manages background GitHub update checks and streaming downloads without blocking the UI thread.
pub struct UpdateManager {
    pub state: UpdateState,
    pub modal_open: bool,
    rx: Option<Receiver<WorkerMsg>>,
    active_release: Option<ReleaseInfo>,
}

impl Default for UpdateManager {
    fn default() -> Self {
        Self {
            state: UpdateState::Idle,
            modal_open: false,
            rx: None,
            active_release: None,
        }
    }
}

impl UpdateManager {
    pub fn start_check(
        &mut self,
        mode: ExecutionMode,
        on_wake: Arc<dyn Fn() + Send + Sync>,
    ) {
        if matches!(
            self.state,
            UpdateState::Checking | UpdateState::Downloading { .. }
        ) {
            return;
        }
        self.state = UpdateState::Checking;
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        thread::Builder::new()
            .name("fmp-update-check".to_string())
            .spawn(move || {
                let res = check_github_release(mode);
                let _ = tx.send(WorkerMsg::CheckResult(res));
                on_wake();
            })
            .ok();
    }

    pub fn start_download(
        &mut self,
        release: ReleaseInfo,
        user_data_dir: PathBuf,
        on_wake: Arc<dyn Fn() + Send + Sync>,
    ) {
        let Some(url) = release.asset_url.clone() else {
            self.state = UpdateState::Error(
                "Bản phát hành trên GitHub chưa đính kèm tệp cài đặt tương ứng.".to_string(),
            );
            return;
        };
        let Some(name) = release.asset_name.clone() else {
            self.state = UpdateState::Error("Thiếu tên tệp cập nhật.".to_string());
            return;
        };
        if !is_trusted_github_download_url(&url) {
            self.state = UpdateState::Error(
                "Liên kết tải về không thuộc tên miền GitHub chính thức.".to_string(),
            );
            return;
        }

        let total = release.asset_size;
        self.active_release = Some(release.clone());
        self.state = UpdateState::Downloading {
            release,
            downloaded: 0,
            total,
        };

        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        thread::Builder::new()
            .name("fmp-update-dl".to_string())
            .spawn(move || {
                let updates_dir = user_data_dir.join("updates");
                let _ = fs::create_dir_all(&updates_dir);
                let dest = updates_dir.join(&name);
                let part = updates_dir.join(format!("{name}.part"));
                let tx_prog = tx.clone();
                let wake_prog = Arc::clone(&on_wake);
                let res = download_https_to_file(&url, &part, |dl, tot| {
                    let _ = tx_prog.send(WorkerMsg::DownloadProgress {
                        downloaded: dl,
                        total: tot.max(total),
                    });
                    wake_prog();
                })
                .and_then(|()| {
                    let _ = fs::remove_file(&dest);
                    fs::rename(&part, &dest)
                        .map(|()| dest)
                        .map_err(|e| format!("Không thể lưu tệp cập nhật: {e}"))
                });
                let _ = tx.send(WorkerMsg::DownloadComplete(res));
                on_wake();
            })
            .ok();
    }

    pub fn poll(&mut self) {
        let mut finished = false;
        let mut msgs = Vec::new();
        if let Some(ref rx) = self.rx {
            while let Ok(m) = rx.try_recv() {
                msgs.push(m);
            }
        }
        for msg in msgs {
            match msg {
                WorkerMsg::CheckResult(Ok(Some(rel))) => {
                    self.active_release = Some(rel.clone());
                    self.state = UpdateState::Available(rel);
                    finished = true;
                }
                WorkerMsg::CheckResult(Ok(None)) => {
                    self.state = UpdateState::UpToDate {
                        checked_version: CURRENT_VERSION.to_string(),
                    };
                    finished = true;
                }
                WorkerMsg::CheckResult(Err(err)) => {
                    self.state = UpdateState::Error(err);
                    finished = true;
                }
                WorkerMsg::DownloadProgress { downloaded, total } => {
                    if let UpdateState::Downloading {
                        downloaded: ref mut d,
                        total: ref mut t,
                        ..
                    } = self.state
                    {
                        *d = downloaded;
                        *t = total;
                    }
                }
                WorkerMsg::DownloadComplete(Ok(path)) => {
                    if let Some(rel) = self.active_release.clone() {
                        self.state = UpdateState::ReadyToApply {
                            release: rel,
                            file_path: path,
                        };
                    }
                    finished = true;
                }
                WorkerMsg::DownloadComplete(Err(err)) => {
                    self.state = UpdateState::Error(err);
                    finished = true;
                }
            }
        }
        if finished {
            self.rx = None;
        }
    }

    pub fn has_available_update(&self) -> Option<&ReleaseInfo> {
        match &self.state {
            UpdateState::Available(r)
            | UpdateState::Downloading { release: r, .. }
            | UpdateState::ReadyToApply { release: r, .. } => Some(r),
            _ => None,
        }
    }
}

/// Launch the downloaded installer (Installed mode) or safe Portable swap-and-relaunch script.
/// Returns `Ok(())` when the caller should exit so the update can complete.
pub fn apply_downloaded_update(cfg: &AppConfig, downloaded_path: &Path) -> Result<(), String> {
    if !downloaded_path.is_file() {
        return Err("Không tìm thấy tệp cập nhật đã tải xuống.".to_string());
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        match cfg.mode {
            ExecutionMode::Installed | ExecutionMode::Development => {
                Command::new(downloaded_path)
                    .spawn()
                    .map_err(|e| format!("Không thể khởi chạy trình cài đặt: {e}"))?;
                Ok(())
            }
            ExecutionMode::Portable => {
                let updates_dir = cfg.user_data_dir.join("updates");
                let script_path = updates_dir.join("apply_portable_update.ps1");
                let pid = std::process::id();
                let zip_str = downloaded_path.to_string_lossy().replace('\'', "''");
                let app_dir = cfg.base_dir.to_string_lossy().replace('\'', "''");
                let exe_str = cfg.exe_path.to_string_lossy().replace('\'', "''");
                let stage_str = updates_dir
                    .join("extracted_stage")
                    .to_string_lossy()
                    .replace('\'', "''");

                let ps_script = format!(
                    "$ErrorActionPreference = 'SilentlyContinue'\r\n\
                     try {{ Wait-Process -Id {pid} -Timeout 15 }} catch {{}}\r\n\
                     Start-Sleep -Milliseconds 400\r\n\
                     $stage = '{stage_str}'\r\n\
                     if (Test-Path $stage) {{ Remove-Item $stage -Recurse -Force }}\r\n\
                     Expand-Archive -Path '{zip_str}' -DestinationPath $stage -Force\r\n\
                     $srcRoot = Join-Path $stage 'FluentMediaPlayer-Portable'\r\n\
                     if (-not (Test-Path $srcRoot)) {{ $srcRoot = $stage }}\r\n\
                     foreach ($item in @('FluentMediaPlayer.exe', 'integrity_manifest.json', 'assets', 'vlc')) {{\r\n\
                         $s = Join-Path $srcRoot $item\r\n\
                         $d = Join-Path '{app_dir}' $item\r\n\
                         if (Test-Path $s) {{ Copy-Item -Path $s -Destination $d -Recurse -Force }}\r\n\
                     }}\r\n\
                     Remove-Item $stage -Recurse -Force\r\n\
                     Start-Process -FilePath '{exe_str}'\r\n"
                );
                fs::write(&script_path, ps_script.as_bytes())
                    .map_err(|e| format!("Không thể tạo script cập nhật Portable: {e}"))?;

                Command::new("powershell.exe")
                    .args([
                        "-NoProfile",
                        "-ExecutionPolicy",
                        "Bypass",
                        "-WindowStyle",
                        "Hidden",
                        "-File",
                    ])
                    .arg(&script_path)
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()
                    .map_err(|e| format!("Không thể chạy tiến trình cập nhật Portable: {e}"))?;
                Ok(())
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (cfg, downloaded_path);
        Err("Cập nhật tự động chỉ hỗ trợ trên Windows.".to_string())
    }
}

/// Open the GitHub Releases page safely in the user's default browser.
pub fn open_releases_page(url: &str) {
    let target = if url.starts_with("https://github.com/") {
        url
    } else {
        RELEASES_PAGE_URL
    };
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let op: Vec<u16> = std::ffi::OsStr::new("open")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let file: Vec<u16> = std::ffi::OsStr::new(target)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}

/// Extract `(major, minor, patch)` from a release `tag_name` or `name` (e.g. `"v3.1.2"` or `"Film Library (V3.0.1 - Rust)"`).
pub fn parse_semver_from_str(text: &str) -> Option<(u32, u32, u32)> {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            let token = &text[start..i];
            let parts: Vec<&str> = token.split('.').filter(|s| !s.is_empty()).collect();
            if parts.len() >= 2 {
                if let (Ok(maj), Ok(min)) = (parts[0].parse::<u32>(), parts[1].parse::<u32>()) {
                    let pat = parts
                        .get(2)
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(0);
                    return Some((maj, min, pat));
                }
            }
        } else {
            i += 1;
        }
    }
    None
}

pub fn parse_semver_from_release(tag_name: &str, title: &str) -> Option<(u32, u32, u32)> {
    parse_semver_from_str(tag_name).or_else(|| parse_semver_from_str(title))
}

pub fn is_trusted_github_download_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("https://github.com/hoangviet24/fim-library-rust/")
        || lower.starts_with("https://objects.githubusercontent.com/")
        || lower.starts_with("https://release-assets.githubusercontent.com/")
}

fn check_github_release(mode: ExecutionMode) -> Result<Option<ReleaseInfo>, String> {
    let body = http_get_string(RELEASES_API_URL)?;
    let releases: Vec<GhRelease> =
        serde_json::from_str(&body).map_err(|e| format!("Dữ liệu phát hành không hợp lệ: {e}"))?;

    let current_ver = parse_semver_from_str(CURRENT_VERSION).unwrap_or((3, 1, 0));

    let mut best: Option<ReleaseInfo> = None;
    for rel in releases.into_iter().filter(|r| !r.draft) {
        let Some(ver) = parse_semver_from_release(&rel.tag_name, &rel.name) else {
            continue;
        };
        let want_suffix = match mode {
            ExecutionMode::Installed | ExecutionMode::Development => ".exe",
            ExecutionMode::Portable => ".zip",
        };
        let chosen_asset = rel
            .assets
            .iter()
            .find(|a| a.name.to_ascii_lowercase().ends_with(want_suffix))
            .or_else(|| rel.assets.first());

        let info = ReleaseInfo {
            version_label: format!("v{}.{}.{}", ver.0, ver.1, ver.2),
            semver: ver,
            title: if rel.name.trim().is_empty() {
                rel.tag_name.clone()
            } else {
                rel.name.clone()
            },
            notes: rel.body.trim().to_string(),
            html_url: if rel.html_url.is_empty() {
                RELEASES_PAGE_URL.to_string()
            } else {
                rel.html_url
            },
            published_at: rel.published_at.chars().take(10).collect(),
            asset_name: chosen_asset.map(|a| a.name.clone()),
            asset_url: chosen_asset.map(|a| a.browser_download_url.clone()),
            asset_size: chosen_asset.map(|a| a.size).unwrap_or(0),
        };

        if best.as_ref().is_none_or(|b| info.semver > b.semver) {
            best = Some(info);
        }
    }

    match best {
        Some(rel) if rel.semver > current_ver => Ok(Some(rel)),
        _ => Ok(None),
    }
}

#[cfg(windows)]
fn parse_https_url(url: &str) -> Result<(String, u16, String), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| "Chỉ hỗ trợ kết nối HTTPS an toàn.".to_string())?;
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port) = match host_port.split_once(':') {
        Some((h, p)) => (h.to_string(), p.parse::<u16>().unwrap_or(443)),
        None => (host_port.to_string(), 443),
    };
    if host.is_empty() {
        return Err("Tên miền không hợp lệ.".to_string());
    }
    Ok((host, port, path.to_string()))
}

#[cfg(windows)]
fn to_wide_null(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(windows)]
fn winhttp_stream<F>(url: &str, mut on_chunk: F) -> Result<(), String>
where
    F: FnMut(&[u8], u64, u64) -> Result<(), String>,
{
    use windows_sys::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
        WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY,
        WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS, WINHTTP_QUERY_CONTENT_LENGTH,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    };

    let (host, port, path) = parse_https_url(url)?;
    let ua = to_wide_null(&format!("FluentMediaPlayer/{CURRENT_VERSION}"));
    let host_w = to_wide_null(&host);
    let path_w = to_wide_null(&path);
    let verb_w = to_wide_null("GET");
    let headers_w = to_wide_null("Accept: application/vnd.github+json\r\n");

    unsafe {
        let session = WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        );
        if session.is_null() {
            return Err("Không thể khởi tạo WinHTTP.".to_string());
        }
        let _ = WinHttpSetTimeouts(session, 8_000, 8_000, 15_000, 30_000);
        let policy = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
        let _ = WinHttpSetOption(
            session,
            WINHTTP_OPTION_REDIRECT_POLICY,
            &policy as *const u32 as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );

        let connect = WinHttpConnect(session, host_w.as_ptr(), port, 0);
        if connect.is_null() {
            WinHttpCloseHandle(session);
            return Err("Không thể kết nối tới GitHub (vui lòng kiểm tra mạng).".to_string());
        }

        let request = WinHttpOpenRequest(
            connect,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            WINHTTP_FLAG_SECURE,
        );
        if request.is_null() {
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err("Không thể tạo yêu cầu HTTPS.".to_string());
        }

        let send_ok = WinHttpSendRequest(
            request,
            headers_w.as_ptr(),
            u32::MAX,
            std::ptr::null(),
            0,
            0,
            0,
        ) != 0;
        let recv_ok = send_ok && WinHttpReceiveResponse(request, std::ptr::null_mut()) != 0;
        if !recv_ok {
            WinHttpCloseHandle(request);
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err("Không thể kết nối tới máy chủ cập nhật GitHub.".to_string());
        }

        let mut status_code: u32 = 0;
        let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
        let _ = WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            &mut status_code as *mut u32 as *mut std::ffi::c_void,
            &mut status_len,
            std::ptr::null_mut(),
        );
        if !(200..300).contains(&status_code) {
            WinHttpCloseHandle(request);
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err(format!("Máy chủ GitHub trả về mã HTTP {status_code}."));
        }

        let mut content_len: u32 = 0;
        let mut cl_size: u32 = std::mem::size_of::<u32>() as u32;
        let has_cl = WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            &mut content_len as *mut u32 as *mut std::ffi::c_void,
            &mut cl_size,
            std::ptr::null_mut(),
        ) != 0;
        let total = if has_cl { content_len as u64 } else { 0 };

        let mut downloaded: u64 = 0;
        let mut buf = vec![0u8; 64 * 1024];
        let mut stream_err = None;

        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(request, &mut avail) == 0 {
                stream_err = Some("Lỗi đọc luồng dữ liệu từ GitHub.".to_string());
                break;
            }
            if avail == 0 {
                break;
            }
            let to_read = (avail as usize).min(buf.len()) as u32;
            let mut read_n: u32 = 0;
            if WinHttpReadData(
                request,
                buf.as_mut_ptr() as *mut std::ffi::c_void,
                to_read,
                &mut read_n,
            ) == 0
            {
                stream_err = Some("Lỗi tải xuống dữ liệu cập nhật.".to_string());
                break;
            }
            if read_n == 0 {
                break;
            }
            downloaded += read_n as u64;
            if let Err(e) = on_chunk(&buf[..read_n as usize], downloaded, total) {
                stream_err = Some(e);
                break;
            }
        }

        WinHttpCloseHandle(request);
        WinHttpCloseHandle(connect);
        WinHttpCloseHandle(session);

        match stream_err {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

#[cfg(windows)]
fn http_get_string(url: &str) -> Result<String, String> {
    let mut bytes = Vec::with_capacity(8192);
    winhttp_stream(url, |chunk, downloaded, _| {
        if downloaded > 4 * 1024 * 1024 {
            return Err("Phản hồi JSON quá lớn.".to_string());
        }
        bytes.extend_from_slice(chunk);
        Ok(())
    })?;
    String::from_utf8(bytes).map_err(|e| format!("Phản hồi UTF-8 không hợp lệ: {e}"))
}

#[cfg(windows)]
fn download_https_to_file<F>(url: &str, dest: &Path, mut on_progress: F) -> Result<(), String>
where
    F: FnMut(u64, u64),
{
    let mut file = File::create(dest).map_err(|e| format!("Không thể tạo tệp tạm: {e}"))?;
    let mut last_reported: u64 = 0;
    winhttp_stream(url, |chunk, downloaded, total| {
        file.write_all(chunk)
            .map_err(|e| format!("Lỗi ghi tệp cập nhật: {e}"))?;
        if downloaded.saturating_sub(last_reported) >= 128 * 1024 || downloaded == total {
            last_reported = downloaded;
            on_progress(downloaded, total);
        }
        Ok(())
    })?;
    file.flush()
        .map_err(|e| format!("Lỗi hoàn tất ghi tệp: {e}"))?;
    Ok(())
}

#[cfg(not(windows))]
fn http_get_string(_url: &str) -> Result<String, String> {
    Err("Trình kiểm tra cập nhật hỗ trợ Windows.".to_string())
}

#[cfg(not(windows))]
fn download_https_to_file<F>(_url: &str, _dest: &Path, _on_progress: F) -> Result<(), String>
where
    F: FnMut(u64, u64),
{
    Err("Trình tải cập nhật hỗ trợ Windows.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_semver_from_tag_or_release_name() {
        assert_eq!(
            parse_semver_from_release("film", "Film Library (V3.0.1 - Rust)"),
            Some((3, 0, 1))
        );
        assert_eq!(
            parse_semver_from_release("v3.2.0", "New Release"),
            Some((3, 2, 0))
        );
        assert_eq!(
            parse_semver_from_release("film", "Version 3.10.4"),
            Some((3, 10, 4))
        );
    }

    #[test]
    fn trusted_download_url_allowlist() {
        assert!(is_trusted_github_download_url(
            "https://github.com/hoangviet24/Fim-library-rust/releases/download/film/FluentMediaPlayer-Setup-x64.exe"
        ));
        assert!(is_trusted_github_download_url(
            "https://objects.githubusercontent.com/github-production-release-asset-2e65be/test.zip"
        ));
        assert!(!is_trusted_github_download_url("http://github.com/hoangviet24/Fim-library-rust/test.exe"));
        assert!(!is_trusted_github_download_url("https://evil.example.com/payload.exe"));
    }
}
