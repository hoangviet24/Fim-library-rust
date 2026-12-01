use std::path::Path;

use egui::{ColorImage, Context, TextureHandle, TextureOptions};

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
