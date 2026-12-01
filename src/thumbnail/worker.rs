use std::collections::VecDeque;
use std::ffi::{c_void, CString};
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use image::codecs::jpeg::JpegEncoder;
use image::{ColorType, ImageBuffer, Rgba};

use crate::config::VALID_VIDEO_EXTENSIONS;
use crate::player::vlc_ffi::VlcApi;
use crate::security::{
    get_safe_thumbnail_path, validate_media_input, verify_contained_file,
};

#[derive(Debug, Clone)]
pub struct ThumbnailEvent {
    pub video_path: PathBuf,
    pub thumb_path: PathBuf,
}

struct CaptureSlot {
    scratch: Vec<u8>,
    captured_rgba: Option<Vec<u8>>,
    frame_count: u32,
    width: usize,
    height: usize,
}

struct CaptureSync {
    slot: Mutex<CaptureSlot>,
    cv: Condvar,
}

unsafe extern "C" fn thumb_lock(opaque: *mut c_void, planes: *mut *mut c_void) -> *mut c_void {
    if opaque.is_null() || planes.is_null() {
        return std::ptr::null_mut();
    }
    let sync = &*(opaque as *const CaptureSync);
    if let Ok(mut g) = sync.slot.lock() {
        *planes = g.scratch.as_mut_ptr() as *mut c_void;
    }
    std::ptr::null_mut()
}

unsafe extern "C" fn thumb_unlock(
    opaque: *mut c_void,
    _picture: *mut c_void,
    _planes: *const *mut c_void,
) {
    if opaque.is_null() {
        return;
    }
    let sync = &*(opaque as *const CaptureSync);
    if let Ok(mut g) = sync.slot.lock() {
        let total = g.width * g.height * 4;
        if g.scratch.len() >= total {
            let mut rgba = vec![0u8; total];
            for (src, dst) in g.scratch[..total]
                .chunks_exact(4)
                .zip(rgba.chunks_exact_mut(4))
            {
                dst[0] = src[2];
                dst[1] = src[1];
                dst[2] = src[0];
                dst[3] = 255;
            }
            g.captured_rgba = Some(rgba);
            g.frame_count = g.frame_count.saturating_add(1);
            sync.cv.notify_all();
        }
    }
}

unsafe extern "C" fn thumb_display(_opaque: *mut c_void, _picture: *mut c_void) {}

/// Zero-cost lazy self-heal: if a currently playing video has a missing or black cached thumbnail,
/// save a crisp resized JPEG directly from a vivid live playback frame (`frame_visual_score >= 34.0`).
pub fn save_live_frame_thumbnail(
    video_path: &Path,
    cache_dir: &Path,
    rgba: &[u8],
    width: usize,
    height: usize,
) -> Option<PathBuf> {
    if width < 16 || height < 16 || rgba.len() < width.saturating_mul(height).saturating_mul(4) {
        return None;
    }
    if frame_visual_score(rgba) < 34.0 {
        return None;
    }
    let out_path = get_safe_thumbnail_path(video_path, cache_dir).ok()?;
    let img: ImageBuffer<Rgba<u8>, _> = ImageBuffer::from_raw(
        width as u32,
        height as u32,
        rgba[..width * height * 4].to_vec(),
    )?;
    let dyn_img = image::DynamicImage::ImageRgba8(img);
    let resized = dyn_img.resize(640, 360, image::imageops::FilterType::Triangle);
    let rgb = resized.to_rgb8();
    let (rw, rh) = rgb.dimensions();

    if let Some(parent) = out_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp_path = out_path.with_extension("jpg.live.tmp");
    let write_ok = (|| -> Result<(), String> {
        let f = File::create(&tmp_path).map_err(|e| e.to_string())?;
        let mut bw = BufWriter::new(f);
        let mut enc = JpegEncoder::new_with_quality(&mut bw, 88);
        enc.encode(rgb.as_raw(), rw, rh, ColorType::Rgb8.into())
            .map_err(|e| e.to_string())?;
        Ok(())
    })();
    if write_ok.is_err() {
        let _ = fs::remove_file(&tmp_path);
        return None;
    }
    if fs::rename(&tmp_path, &out_path).is_err() {
        let _ = fs::remove_file(&tmp_path);
        return None;
    }
    Some(out_path)
}

/// Visual quality score for a decoded RGBA frame (`0.0` = unusable black/uniform/solid color,
/// higher = richer luminance & color detail).
pub fn frame_visual_score(rgba: &[u8]) -> f32 {
    if rgba.len() < 16 {
        return 0.0;
    }
    let mut count = 0.0_f64;
    let mut sum_l = 0.0_f64;
    let mut sum_l2 = 0.0_f64;
    let mut min_r = 255u8;
    let mut max_r = 0u8;
    let mut min_g = 255u8;
    let mut max_g = 0u8;
    let mut min_b = 255u8;
    let mut max_b = 0u8;
    let mut bright_px = 0usize;

    for px in rgba.chunks_exact(4).step_by(7) {
        let (r, g, b) = (px[0], px[1], px[2]);
        let luma = (r as f64) * 0.299 + (g as f64) * 0.587 + (b as f64) * 0.114;
        sum_l += luma;
        sum_l2 += luma * luma;
        min_r = min_r.min(r);
        max_r = max_r.max(r);
        min_g = min_g.min(g);
        max_g = max_g.max(g);
        min_b = min_b.min(b);
        max_b = max_b.max(b);
        if luma > 28.0 {
            bright_px += 1;
        }
        count += 1.0;
    }
    if count < 4.0 {
        return 0.0;
    }

    let mean_l = sum_l / count;
    let var_l = (sum_l2 / count - mean_l * mean_l).max(0.0);
    let std_l = var_l.sqrt();
    let max_channel_span = (max_r - min_r).max(max_g - min_g).max(max_b - min_b);
    let bright_pct = (bright_px as f64 / count) * 100.0;

    // Reject completely black, washed-out solid white, or solid/near-uniform frames
    if mean_l < 14.0 && bright_pct < 5.0 {
        return 0.0;
    }
    if mean_l > 246.0 && std_l < 10.0 {
        return 0.0;
    }
    if std_l < 9.5 && max_channel_span < 24 {
        return 0.0;
    }

    (std_l as f32) + (max_channel_span as f32) * 0.15
}

/// Returns `true` if the decoded RGBA frame is black, solid-color, or nearly uniform.
pub fn is_frame_mostly_black(rgba: &[u8]) -> bool {
    frame_visual_score(rgba) <= 0.01
}

/// Capture a single scaled `RGBA` frame `(width x height)` at `target_ms` using a headless `libVLC` player,
/// verifying `player_get_time` actually reached `target_ms` before accepting a decoded frame.
/// Stops and releases the media handle immediately before returning.
pub fn capture_video_frame_rgba(
    video_path: &Path,
    vlc_dir: &Path,
    target_ms: i64,
    width: u32,
    height: u32,
    cancel: Option<&AtomicBool>,
) -> Option<Vec<u8>> {
    let rgba = capture_video_frame_rgba_inner(video_path, vlc_dir, target_ms, width, height, cancel, target_ms > 200);
    if rgba.is_some() || target_ms <= 200 || cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
        return rgba;
    }
    // Short clip fallback (e.g. target_ms > video duration where `:start-time` hits EOF immediately)
    capture_video_frame_rgba_inner(video_path, vlc_dir, target_ms, width, height, cancel, false)
}

fn capture_video_frame_rgba_inner(
    video_path: &Path,
    vlc_dir: &Path,
    target_ms: i64,
    width: u32,
    height: u32,
    cancel: Option<&AtomicBool>,
    use_start_time_hint: bool,
) -> Option<Vec<u8>> {
    let abs_video = validate_media_input(&video_path.to_string_lossy(), VALID_VIDEO_EXTENSIONS).ok()?;
    let api = VlcApi::global(vlc_dir).ok()?;

    let args = [
        "--quiet",
        "--no-video-title-show",
        "--no-metadata-network-access",
        "--no-lua",
        "--no-audio",
        "--no-spu",
        "--no-osd",
        "--aout=dummy",
        "--avcodec-fast",
    ];
    let c_args: Vec<CString> = args.iter().filter_map(|s| CString::new(*s).ok()).collect();
    let c_ptrs: Vec<*const i8> = c_args.iter().map(|s| s.as_ptr()).collect();
    let c_path = CString::new(abs_video.to_string_lossy().as_bytes()).ok()?;

    let w = (width.max(16) & !1) as usize;
    let h = (height.max(16) & !1) as usize;

    let sync = Box::new(CaptureSync {
        slot: Mutex::new(CaptureSlot {
            scratch: vec![0u8; w * h * 4],
            captured_rgba: None,
            frame_count: 0,
            width: w,
            height: h,
        }),
        cv: Condvar::new(),
    });

    // SAFETY: Isolated headless `libVLC` instance + player; `player_stop` and `player_release` are guaranteed
    // to complete BEFORE `sync` is dropped at the end of this function.
    unsafe {
        let inst = (api.new_instance)(c_ptrs.len() as i32, c_ptrs.as_ptr());
        if inst.is_null() {
            return None;
        }
        let mp = (api.player_new)(inst);
        if mp.is_null() {
            (api.release_instance)(inst);
            return None;
        }

        let media = (api.media_new_path)(inst, c_path.as_ptr());
        if media.is_null() {
            (api.player_release)(mp);
            (api.release_instance)(inst);
            return None;
        }

        if use_start_time_hint && target_ms > 200 {
            if let Some(add_opt) = api.media_add_option {
                let start_opt = format!(":start-time={:.3}", (target_ms as f64) / 1000.0);
                if let Ok(c_opt) = CString::new(start_opt) {
                    add_opt(media, c_opt.as_ptr());
                }
            }
        }

        let sync_ptr = (&*sync as *const CaptureSync) as *mut c_void;
        (api.video_set_callbacks)(
            mp,
            Some(thumb_lock),
            Some(thumb_unlock),
            Some(thumb_display),
            sync_ptr,
        );
        (api.video_set_format)(
            mp,
            b"RV32\0".as_ptr() as *const i8,
            w as u32,
            h as u32,
            (w * 4) as u32,
        );
        (api.player_set_media)(mp, media);
        (api.media_release)(media);

        if (api.player_play)(mp) == 0 {
            let deadline_first = Instant::now() + Duration::from_millis(2400);
            if let Ok(mut g) = sync.slot.lock() {
                while g.frame_count == 0 && Instant::now() < deadline_first {
                    if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
                        break;
                    }
                    let (ng, _) = sync
                        .cv
                        .wait_timeout(g, Duration::from_millis(60))
                        .unwrap_or_else(|e| e.into_inner());
                    g = ng;
                }
            }

            let cancelled = cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false);
            if !cancelled && target_ms > 200 {
                let len = (api.player_get_length)(mp);
                let effective_target = if len > 0 {
                    target_ms.min((len - 250).max(0))
                } else {
                    target_ms
                };
                let cur_t = (api.player_get_time)(mp);
                // If `:start-time` didn't land near `effective_target` (some containers ignore it),
                // explicitly seek and wait until `player_get_time` reaches the target window AND a
                // fresh post-seek frame is unlocked (never returning stale t=0 pipeline frames).
                if effective_target > 200 && (cur_t - effective_target).abs() > 4000 {
                    (api.player_set_time)(mp, effective_target);
                    let deadline_seek = Instant::now() + Duration::from_millis(2200);
                    let mut reached_at_count: Option<u32> = None;
                    if let Ok(mut g) = sync.slot.lock() {
                        while Instant::now() < deadline_seek {
                            if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
                                break;
                            }
                            let now_t = (api.player_get_time)(mp);
                            let in_window = (now_t - effective_target).abs() <= 5000
                                || (len > 0 && effective_target >= len - 2000 && now_t >= len - 6000);
                            if in_window {
                                match reached_at_count {
                                    None => reached_at_count = Some(g.frame_count),
                                    Some(base) if g.frame_count > base => break,
                                    _ => {}
                                }
                            }
                            let (ng, _) = sync
                                .cv
                                .wait_timeout(g, Duration::from_millis(45))
                                .unwrap_or_else(|e| e.into_inner());
                            g = ng;
                        }
                    }
                }
            }
        }

        (api.player_stop)(mp);
        (api.player_set_media)(mp, std::ptr::null_mut());
        (api.video_set_callbacks)(mp, None, None, None, std::ptr::null_mut());
        (api.player_release)(mp);
        (api.release_instance)(inst);
    }

    sync.slot.lock().ok().and_then(|mut g| g.captured_rgba.take())
}

/// Return an existing cached thumbnail path inside `cache_dir` if valid and non-empty.
pub fn get_cached_thumbnail(video_path: &Path, cache_dir: &Path) -> Option<PathBuf> {
    let thumb_path = get_safe_thumbnail_path(video_path, cache_dir).ok()?;
    if verify_contained_file(&thumb_path, cache_dir) {
        if let Ok(meta) = fs::metadata(&thumb_path) {
            if meta.len() > 0 {
                return Some(thumb_path);
            }
        }
    }
    None
}

pub fn invalidate_thumbnail(video_path: &Path, cache_dir: &Path) {
    if let Ok(thumb_path) = get_safe_thumbnail_path(video_path, cache_dir) {
        if verify_contained_file(&thumb_path, cache_dir) {
            let _ = fs::remove_file(thumb_path);
        }
    }
}

pub fn relocate_thumbnail(old_video: &Path, new_video: &Path, cache_dir: &Path) {
    if let (Ok(old_t), Ok(new_t)) = (
        get_safe_thumbnail_path(old_video, cache_dir),
        get_safe_thumbnail_path(new_video, cache_dir),
    ) {
        if old_t != new_t && verify_contained_file(&old_t, cache_dir) {
            let _ = fs::rename(old_t, new_t);
        }
    }
}

/// Check whether an existing cached thumbnail JPEG on disk is predominantly black (e.g. from older versions).
pub fn is_image_file_mostly_black(path: &Path) -> bool {
    let Ok(img) = image::open(path) else {
        return true;
    };
    let rgba = img.into_rgba8();
    is_frame_mostly_black(rgba.as_raw())
}

/// Look for an optional user-supplied poster/cover image beside the video (`<stem>.jpg`, `<stem>.png`, etc.).
pub fn find_sidecar_poster(video_path: &Path) -> Option<PathBuf> {
    let parent = video_path.parent()?;
    let stem = video_path.file_stem()?.to_str()?;
    for ext in ["jpg", "jpeg", "png", "webp"] {
        let cand = parent.join(format!("{stem}.{ext}"));
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Generate and atomically write a crisp `480x270` (16:9) JPEG thumbnail into `cache_dir`,
/// sampling representative mid-movie scenes (15% / 32% / 55% of duration) so it never settles on
/// a black intro fade-in frame.
pub fn generate_thumbnail_sync(
    video_path: &Path,
    cache_dir: &Path,
    vlc_dir: &Path,
    cancel: Option<&AtomicBool>,
) -> Option<PathBuf> {
    if let Some(sidecar) = find_sidecar_poster(video_path) {
        return Some(sidecar);
    }

    if let Some(existing) = get_cached_thumbnail(video_path, cache_dir) {
        if !is_image_file_mostly_black(&existing) {
            return Some(existing);
        }
        let _ = fs::remove_file(&existing);
    }

    let abs_video = validate_media_input(&video_path.to_string_lossy(), VALID_VIDEO_EXTENSIONS).ok()?;
    let thumb_path = get_safe_thumbnail_path(&abs_video, cache_dir).ok()?;

    let w = 640u32;
    let h = 360u32;
    let rgba = capture_representative_frame_rgba(&abs_video, vlc_dir, w, h, cancel)?;

    let img_buf: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_raw(w, h, rgba)?;
    let rgb_img = image::DynamicImage::ImageRgba8(img_buf).to_rgb8();

    let tmp_path = PathBuf::from(format!("{}.{}.tmp.jpg", thumb_path.display(), std::process::id()));
    let write_res = (|| -> std::io::Result<()> {
        let f = File::create(&tmp_path)?;
        let mut writer = BufWriter::new(f);
        let mut enc = JpegEncoder::new_with_quality(&mut writer, 86);
        enc.encode(rgb_img.as_raw(), w, h, ColorType::Rgb8.into())
            .map_err(std::io::Error::other)?;
        Ok(())
    })();

    if write_res.is_ok() && tmp_path.is_file() {
        if fs::rename(&tmp_path, &thumb_path).is_ok() {
            return Some(thumb_path);
        }
    }
    let _ = fs::remove_file(&tmp_path);
    None
}

/// Sample representative timestamps (15%, 32%, 55% of total duration — or 15s/60s/180s fallback)
/// inside a single headless `libVLC` session and return the first vivid (non-black) frame.
fn capture_representative_frame_rgba(
    abs_video: &Path,
    vlc_dir: &Path,
    width: u32,
    height: u32,
    cancel: Option<&AtomicBool>,
) -> Option<Vec<u8>> {
    let api = VlcApi::global(vlc_dir).ok()?;
    let args = [
        "--quiet",
        "--no-video-title-show",
        "--no-metadata-network-access",
        "--no-lua",
        "--no-audio",
        "--no-spu",
        "--no-osd",
        "--aout=dummy",
        "--avcodec-fast",
    ];
    let c_args: Vec<CString> = args.iter().filter_map(|s| CString::new(*s).ok()).collect();
    let c_ptrs: Vec<*const i8> = c_args.iter().map(|s| s.as_ptr()).collect();
    let c_path = CString::new(abs_video.to_string_lossy().as_bytes()).ok()?;

    let w = (width.max(16) & !1) as usize;
    let h = (height.max(16) & !1) as usize;

    let sync = Box::new(CaptureSync {
        slot: Mutex::new(CaptureSlot {
            scratch: vec![0u8; w * h * 4],
            captured_rgba: None,
            frame_count: 0,
            width: w,
            height: h,
        }),
        cv: Condvar::new(),
    });

    let mut best_rgba: Option<Vec<u8>> = None;

    unsafe {
        let inst = (api.new_instance)(c_ptrs.len() as i32, c_ptrs.as_ptr());
        if inst.is_null() {
            return None;
        }
        let mp = (api.player_new)(inst);
        if mp.is_null() {
            (api.release_instance)(inst);
            return None;
        }
        let media = (api.media_new_path)(inst, c_path.as_ptr());
        if media.is_null() {
            (api.player_release)(mp);
            (api.release_instance)(inst);
            return None;
        }

        let sync_ptr = (&*sync as *const CaptureSync) as *mut c_void;
        (api.video_set_callbacks)(
            mp,
            Some(thumb_lock),
            Some(thumb_unlock),
            Some(thumb_display),
            sync_ptr,
        );
        (api.video_set_format)(
            mp,
            b"RV32\0".as_ptr() as *const i8,
            w as u32,
            h as u32,
            (w * 4) as u32,
        );
        (api.player_set_media)(mp, media);
        (api.media_release)(media);

        if (api.player_play)(mp) == 0 {
            // Wait for decoder init & first frame so `player_get_length` is populated
            let deadline_init = Instant::now() + Duration::from_millis(2400);
            if let Ok(mut g) = sync.slot.lock() {
                while g.frame_count == 0 && Instant::now() < deadline_init {
                    if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
                        break;
                    }
                    let (ng, _) = sync
                        .cv
                        .wait_timeout(g, Duration::from_millis(50))
                        .unwrap_or_else(|e| e.into_inner());
                    g = ng;
                }
                best_rgba = g.captured_rgba.clone();
            }

            let len = (api.player_get_length)(mp).max(0);
            let candidates: Vec<i64> = if len > 8_000 {
                vec![
                    ((len as f64) * 0.15) as i64,
                    ((len as f64) * 0.28) as i64,
                    ((len as f64) * 0.45) as i64,
                    ((len as f64) * 0.65) as i64,
                ]
            } else if len > 1_000 {
                vec![((len as f64) * 0.35) as i64]
            } else {
                vec![15_000, 60_000]
            };

            let mut best_score = best_rgba
                .as_deref()
                .map(frame_visual_score)
                .unwrap_or(0.0);

            for target_ms in candidates {
                if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
                    break;
                }
                let effective = if len > 0 {
                    target_ms.clamp(250, (len - 250).max(250))
                } else {
                    target_ms
                };
                if let Ok(mut g) = sync.slot.lock() {
                    g.captured_rgba = None;
                }
                (api.player_set_time)(mp, effective);

                let deadline_seek = Instant::now() + Duration::from_millis(2000);
                let mut reached_at: Option<u32> = None;
                if let Ok(mut g) = sync.slot.lock() {
                    while Instant::now() < deadline_seek {
                        if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
                            break;
                        }
                        let now_t = (api.player_get_time)(mp);
                        let in_window = (now_t - effective).abs() <= 5000
                            || (len > 0 && effective >= len - 2500 && now_t >= len - 6000);
                        if in_window {
                            match reached_at {
                                None => reached_at = Some(g.frame_count),
                                Some(base) if g.frame_count > base && g.captured_rgba.is_some() => {
                                    break;
                                }
                                _ => {}
                            }
                        }
                        let (ng, _) = sync
                            .cv
                            .wait_timeout(g, Duration::from_millis(40))
                            .unwrap_or_else(|e| e.into_inner());
                        g = ng;
                    }
                    if let Some(frame) = g.captured_rgba.take() {
                        let score = frame_visual_score(&frame);
                        if score > best_score || best_rgba.is_none() {
                            best_score = score;
                            best_rgba = Some(frame);
                        }
                        // Stop early as soon as we have a clearly rich, usable scene frame
                        if score >= 26.0 {
                            break;
                        }
                    }
                }
            }
        }

        (api.player_stop)(mp);
        (api.player_set_media)(mp, std::ptr::null_mut());
        (api.video_set_callbacks)(mp, None, None, None, std::ptr::null_mut());
        (api.player_release)(mp);
        (api.release_instance)(inst);
    }

    best_rgba
}

struct WorkerState {
    queue: VecDeque<(u64, PathBuf)>,
    running: bool,
}

/// Background non-blocking thumbnail worker with safe task queue replacement and cancellation.
pub struct ThumbnailWorker {
    shared: Arc<(Mutex<WorkerState>, Condvar)>,
    cancel_current: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    rx: Receiver<ThumbnailEvent>,
    handle: Option<JoinHandle<()>>,
}

impl ThumbnailWorker {
    pub fn new(
        cache_dir: PathBuf,
        vlc_dir: PathBuf,
        on_wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let shared = Arc::new((
            Mutex::new(WorkerState {
                queue: VecDeque::new(),
                running: true,
            }),
            Condvar::new(),
        ));
        let cancel_current = Arc::new(AtomicBool::new(false));
        let generation = Arc::new(AtomicU64::new(1));
        let (tx, rx): (Sender<ThumbnailEvent>, Receiver<ThumbnailEvent>) = mpsc::channel();

        let shared_bg = Arc::clone(&shared);
        let cancel_bg = Arc::clone(&cancel_current);
        let gen_bg = Arc::clone(&generation);

        let handle = thread::Builder::new()
            .name("fmp-thumb-worker".to_string())
            .spawn(move || loop {
                let task = {
                    let (lock, cv) = &*shared_bg;
                    let mut state = match lock.lock() {
                        Ok(g) => g,
                        Err(_) => break,
                    };
                    while state.running && state.queue.is_empty() {
                        state = match cv.wait(state) {
                            Ok(g) => g,
                            Err(_) => return,
                        };
                    }
                    if !state.running {
                        break;
                    }
                    state.queue.pop_front()
                };

                let Some((task_gen, video_path)) = task else {
                    continue;
                };
                if task_gen != gen_bg.load(Ordering::Acquire) {
                    continue;
                }
                cancel_bg.store(false, Ordering::Release);

                if let Some(thumb_path) =
                    generate_thumbnail_sync(&video_path, &cache_dir, &vlc_dir, Some(&cancel_bg))
                {
                    if task_gen == gen_bg.load(Ordering::Acquire) {
                        let _ = tx.send(ThumbnailEvent {
                            video_path,
                            thumb_path,
                        });
                        on_wake();
                    }
                }
            })
            .ok();

        Self {
            shared,
            cancel_current,
            generation,
            rx,
            handle,
        }
    }

    pub fn set_tasks(&self, paths: Vec<PathBuf>) {
        let new_gen = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        self.cancel_current.store(true, Ordering::Release);
        let (lock, cv) = &*self.shared;
        if let Ok(mut state) = lock.lock() {
            state.queue.clear();
            for p in paths {
                state.queue.push_back((new_gen, p));
            }
            cv.notify_all();
        }
    }

    pub fn enqueue(&self, path: PathBuf) {
        let cur_gen = self.generation.load(Ordering::Acquire);
        let (lock, cv) = &*self.shared;
        if let Ok(mut state) = lock.lock() {
            if !state.queue.iter().any(|(_, p)| p == &path) {
                state.queue.push_back((cur_gen, path));
                cv.notify_one();
            }
        }
    }

    pub fn clear_tasks(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.cancel_current.store(true, Ordering::Release);
        let (lock, _) = &*self.shared;
        if let Ok(mut state) = lock.lock() {
            state.queue.clear();
        }
    }

    pub fn poll(&self) -> Option<ThumbnailEvent> {
        self.rx.try_recv().ok()
    }

    pub fn stop(&mut self) {
        self.clear_tasks();
        let (lock, cv) = &*self.shared;
        if let Ok(mut state) = lock.lock() {
            state.running = false;
            cv.notify_all();
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for ThumbnailWorker {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_black_white_and_solid_color_frames_but_accepts_vivid_scenes() {
        let black = vec![0u8; 64 * 36 * 4];
        let mut white = vec![255u8; 64 * 36 * 4];
        for px in white.chunks_exact_mut(4) {
            px[3] = 255;
        }
        let mut solid_green = vec![0u8; 64 * 36 * 4];
        for px in solid_green.chunks_exact_mut(4) {
            px[0] = 20;
            px[1] = 160;
            px[2] = 40;
            px[3] = 255;
        }
        let mut vivid = vec![0u8; 64 * 36 * 4];
        for (idx, px) in vivid.chunks_exact_mut(4).enumerate() {
            px[0] = ((idx * 7) % 256) as u8;
            px[1] = ((idx * 13 + 40) % 256) as u8;
            px[2] = ((idx * 19 + 90) % 256) as u8;
            px[3] = 255;
        }

        assert!(is_frame_mostly_black(&black));
        assert!(is_frame_mostly_black(&white));
        assert!(is_frame_mostly_black(&solid_green));
        assert!(!is_frame_mostly_black(&vivid));
        assert!(frame_visual_score(&vivid) > 26.0);
    }
}
