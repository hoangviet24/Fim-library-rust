use std::path::{Path, PathBuf};

use chrono::Local;
use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use image::{ImageBuffer, Rgba};

/// Prevent Windows display sleep / screensaver while actively playing video (`active = true`),
/// and restore normal power management when paused, stopped, or exiting (`active = false`).
pub fn set_display_keep_awake(active: bool) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Power::{
            SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
        };
        let flags = if active {
            ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED
        } else {
            ES_CONTINUOUS
        };
        // SAFETY: Standard Win32 thread execution state API.
        unsafe {
            let _ = SetThreadExecutionState(flags);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = active;
    }
}

/// Resolve the screenshot directory: prefers `<app_base_dir>\screenshots` (right beside `assets/` and `vlc/`),
/// falling back to `<user_data_dir>\screenshots` only if `<app_base_dir>` is read-only (e.g. `Program Files`).
pub fn resolve_screenshot_dir(base_dir: &Path, user_data_dir: &Path) -> PathBuf {
    let primary = base_dir.join("screenshots");
    if std::fs::create_dir_all(&primary).is_ok() {
        let probe = primary.join(".fmp_write_probe");
        if std::fs::write(&probe, b"").is_ok() {
            let _ = std::fs::remove_file(&probe);
            return primary;
        }
    }
    let fallback = user_data_dir.join("screenshots");
    let _ = std::fs::create_dir_all(&fallback);
    fallback
}

/// Save a 100% native-resolution clean PNG screenshot (no HUD overlays) into `<app_dir>\screenshots\`.
pub fn save_clean_screenshot(
    rgba: &[u8],
    width: usize,
    height: usize,
    movie_title: &str,
    base_dir: &Path,
    user_data_dir: &Path,
) -> Result<PathBuf, String> {
    if width == 0 || height == 0 || rgba.len() < width.saturating_mul(height).saturating_mul(4) {
        return Err("Chưa có khung hình video nào để chụp.".to_string());
    }
    let out_dir = resolve_screenshot_dir(base_dir, user_data_dir);
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| format!("Không thể tạo thư mục ảnh chụp: {e}"))?;

    let safe_title: String = movie_title
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .take(48)
        .collect::<String>()
        .trim()
        .to_string();
    let slug = if safe_title.is_empty() {
        "Screenshot".to_string()
    } else {
        safe_title
    };
    let ts = Local::now().format("%Y%m%d_%H%M%S");
    let out_path = out_dir.join(format!("{slug}_{ts}.png"));

    let img: ImageBuffer<Rgba<u8>, _> = ImageBuffer::from_raw(
        width as u32,
        height as u32,
        rgba[..width * height * 4].to_vec(),
    )
    .ok_or_else(|| "Dữ liệu khung hình không hợp lệ.".to_string())?;
    img.save(&out_path)
        .map_err(|e| format!("Không thể lưu ảnh chụp: {e}"))?;
    Ok(out_path)
}

/// Strip video file extension to display a clean human-friendly movie title.
pub fn clean_movie_title(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| path.file_name().and_then(|s| s.to_str()))
        .unwrap_or("Video")
        .to_string()
}

/// Returns `true` if `path` is an existing external subtitle file supported by libVLC.
pub fn is_subtitle_file(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|s| s.to_str())
            .map(|e| matches!(e.to_ascii_lowercase().as_str(), "srt" | "ass" | "ssa" | "vtt" | "sub"))
            .unwrap_or(false)
}

/// Load a crisp thumbnail texture plus a lightweight 28x16 soft-blurred ambient backdrop texture.
pub fn load_thumb_and_backdrop(
    ctx: &Context,
    norm_key: &str,
    path: &Path,
) -> Option<(TextureHandle, TextureHandle)> {
    if !path.is_file() {
        return None;
    }
    let dyn_img = image::open(path).ok()?;
    let rgba = dyn_img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let color_img = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
    let tex = ctx.load_texture(format!("thumb_{norm_key}"), color_img, TextureOptions::LINEAR);

    let blurred = dyn_img
        .resize_exact(28, 16, image::imageops::FilterType::Triangle)
        .blur(2.0)
        .to_rgba8();
    let (bw, bh) = blurred.dimensions();
    let blur_img = ColorImage::from_rgba_unmultiplied([bw as usize, bh as usize], blurred.as_raw());
    let blur_tex = ctx.load_texture(
        format!("backdrop_{norm_key}"),
        blur_img,
        TextureOptions::LINEAR,
    );
    Some((tex, blur_tex))
}

/// Load a single static image texture (e.g. app logo or Properties preview).
pub fn load_image_texture(ctx: &Context, name: &str, path: &Path) -> Option<TextureHandle> {
    if !path.is_file() {
        return None;
    }
    let dyn_img = image::open(path).ok()?;
    let rgba = dyn_img.into_rgba8();
    let (w, h) = rgba.dimensions();
    let color_img = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
    Some(ctx.load_texture(name.to_string(), color_img, TextureOptions::LINEAR))
}
