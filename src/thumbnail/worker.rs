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

/// Capture a single scaled `RGBA` frame `(width x height)` at `target_ms` using a headless `libVLC` player,
/// stopping and releasing the media handle immediately before returning.
pub fn capture_video_frame_rgba(
    video_path: &Path,
    vlc_dir: &Path,
    target_ms: i64,
    width: u32,
    height: u32,
    cancel: Option<&AtomicBool>,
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
            let deadline_first = Instant::now() + Duration::from_millis(2200);
            if let Ok(mut g) = sync.slot.lock() {
                while g.frame_count == 0 && Instant::now() < deadline_first {
                    if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
                        break;
                    }
                    let (ng, _) = sync.cv.wait_timeout(g, Duration::from_millis(80)).unwrap_or_else(|e| e.into_inner());
                    g = ng;
                }
            }

            let cancelled = cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false);
            if !cancelled && target_ms > 0 {
                let len = (api.player_get_length)(mp);
                let effective_target = if len > 0 {
                    target_ms.min((len - 250).max(0))
                } else {
                    target_ms
                };
                if effective_target > 200 {
                    let prev_count = sync.slot.lock().map(|g| g.frame_count).unwrap_or(0);
                    (api.player_set_time)(mp, effective_target);
                    let deadline_seek = Instant::now() + Duration::from_millis(1600);
                    if let Ok(mut g) = sync.slot.lock() {
                        while g.frame_count <= prev_count && Instant::now() < deadline_seek {
                            if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
                                break;
                            }
                            let (ng, _) = sync
                                .cv
                                .wait_timeout(g, Duration::from_millis(80))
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

/// Generate and atomically write a `240x135` (16:9 crisp) JPEG thumbnail into `cache_dir`.
pub fn generate_thumbnail_sync(
    video_path: &Path,
    cache_dir: &Path,
    vlc_dir: &Path,
    cancel: Option<&AtomicBool>,
) -> Option<PathBuf> {
    if let Some(existing) = get_cached_thumbnail(video_path, cache_dir) {
        return Some(existing);
    }

    let abs_video = validate_media_input(&video_path.to_string_lossy(), VALID_VIDEO_EXTENSIONS).ok()?;
    let thumb_path = get_safe_thumbnail_path(&abs_video, cache_dir).ok()?;

    let w = 240u32;
    let h = 136u32;
    let rgba = capture_video_frame_rgba(&abs_video, vlc_dir, 5000, w, h, cancel)?;

    let img_buf: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_raw(w, h, rgba)?;
    let rgb_img = image::DynamicImage::ImageRgba8(img_buf).to_rgb8();

    let tmp_path = PathBuf::from(format!("{}.{}.tmp.jpg", thumb_path.display(), std::process::id()));
    let write_res = (|| -> std::io::Result<()> {
        let f = File::create(&tmp_path)?;
        let mut writer = BufWriter::new(f);
        let mut enc = JpegEncoder::new_with_quality(&mut writer, 85);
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
