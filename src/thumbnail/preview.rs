use std::collections::{HashMap, VecDeque};
use std::ffi::{c_void, CString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use egui::ColorImage;

use crate::config::VALID_VIDEO_EXTENSIONS;
use crate::player::vlc_ffi::{libvlc_instance_t, libvlc_media_player_t, VlcApi};
use crate::security::validate_media_input;
use crate::utils::normalize_path_key;

const PREVIEW_W: u32 = 160;
const PREVIEW_H: u32 = 90;

#[derive(Clone)]
pub struct PreviewEvent {
    pub norm_key: String,
    pub bucket_sec: u64,
    pub image: Arc<ColorImage>,
}

struct PreviewTaskState {
    pending: Option<(PathBuf, u64)>,
    release_requested: bool,
    media_attached: bool,
    running: bool,
}

struct PreviewFrameSlot {
    scratch: Vec<u8>,
    rgba: Option<Vec<u8>>,
    frame_seq: u64,
    width: usize,
    height: usize,
}

struct PreviewSync {
    slot: Mutex<PreviewFrameSlot>,
    cv: Condvar,
}

unsafe extern "C" fn preview_lock(opaque: *mut c_void, planes: *mut *mut c_void) -> *mut c_void {
    if opaque.is_null() || planes.is_null() {
        return std::ptr::null_mut();
    }
    let sync = &*(opaque as *const PreviewSync);
    if let Ok(mut g) = sync.slot.lock() {
        *planes = g.scratch.as_mut_ptr() as *mut c_void;
    }
    std::ptr::null_mut()
}

unsafe extern "C" fn preview_unlock(
    opaque: *mut c_void,
    _picture: *mut c_void,
    _planes: *const *mut c_void,
) {
    if opaque.is_null() {
        return;
    }
    let sync = &*(opaque as *const PreviewSync);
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
            g.rgba = Some(rgba);
            g.frame_seq = g.frame_seq.saturating_add(1);
            sync.cv.notify_all();
        }
    }
}

unsafe extern "C" fn preview_display(_opaque: *mut c_void, _picture: *mut c_void) {}

/// Persistent headless `libVLC` seeker owned strictly by the preview worker thread.
/// Reusing one player per video makes seekbar hover scrubbing fast (~50-150ms) and ensures
/// every captured frame is verified against `libvlc_media_player_get_time`.
struct PersistentPreviewSession {
    api: &'static VlcApi,
    inst: *mut libvlc_instance_t,
    mp: *mut libvlc_media_player_t,
    sync: Box<PreviewSync>,
    loaded_norm_key: Option<String>,
    duration_ms: i64,
}

impl PersistentPreviewSession {
    fn new(vlc_dir: &Path) -> Option<Self> {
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

        let w = PREVIEW_W as usize;
        let h = PREVIEW_H as usize;
        let sync = Box::new(PreviewSync {
            slot: Mutex::new(PreviewFrameSlot {
                scratch: vec![0u8; w * h * 4],
                rgba: None,
                frame_seq: 0,
                width: w,
                height: h,
            }),
            cv: Condvar::new(),
        });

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
            let sync_ptr = (&*sync as *const PreviewSync) as *mut c_void;
            (api.video_set_callbacks)(
                mp,
                Some(preview_lock),
                Some(preview_unlock),
                Some(preview_display),
                sync_ptr,
            );
            (api.video_set_format)(
                mp,
                b"RV32\0".as_ptr() as *const i8,
                PREVIEW_W,
                PREVIEW_H,
                PREVIEW_W * 4,
            );
            Some(Self {
                api,
                inst,
                mp,
                sync,
                loaded_norm_key: None,
                duration_ms: 0,
            })
        }
    }

    fn detach_media(&mut self) {
        if self.loaded_norm_key.is_some() {
            unsafe {
                (self.api.player_stop)(self.mp);
                (self.api.player_set_media)(self.mp, std::ptr::null_mut());
            }
            self.loaded_norm_key = None;
            self.duration_ms = 0;
            if let Ok(mut g) = self.sync.slot.lock() {
                g.rgba = None;
            }
        }
    }

    fn capture_at(
        &mut self,
        video_path: &Path,
        target_ms: i64,
        cancel: &AtomicBool,
    ) -> Option<Vec<u8>> {
        let abs_video =
            validate_media_input(&video_path.to_string_lossy(), VALID_VIDEO_EXTENSIONS).ok()?;
        let norm_key = normalize_path_key(&abs_video);
        let same_video = self.loaded_norm_key.as_deref() == Some(norm_key.as_str());

        unsafe {
            if !same_video {
                self.detach_media();
                let c_path = CString::new(abs_video.to_string_lossy().as_bytes()).ok()?;
                let media = (self.api.media_new_path)(self.inst, c_path.as_ptr());
                if media.is_null() {
                    return None;
                }
                if target_ms > 200 {
                    if let Some(add_opt) = self.api.media_add_option {
                        let start_opt = format!(":start-time={:.3}", (target_ms as f64) / 1000.0);
                        if let Ok(c_opt) = CString::new(start_opt) {
                            add_opt(media, c_opt.as_ptr());
                        }
                    }
                }
                if let Ok(mut g) = self.sync.slot.lock() {
                    g.rgba = None;
                    g.frame_seq = 0;
                }
                (self.api.player_set_media)(self.mp, media);
                (self.api.media_release)(media);
                if (self.api.player_play)(self.mp) != 0 {
                    (self.api.player_set_media)(self.mp, std::ptr::null_mut());
                    return None;
                }
                self.loaded_norm_key = Some(norm_key);

                // Wait for decoder initialization & first decoded frame
                let init_deadline = Instant::now() + Duration::from_millis(2400);
                if let Ok(mut g) = self.sync.slot.lock() {
                    while g.frame_seq == 0 && Instant::now() < init_deadline {
                        if cancel.load(Ordering::Acquire) {
                            (self.api.player_set_pause)(self.mp, 1);
                            return None;
                        }
                        let (ng, _) = self
                            .sync
                            .cv
                            .wait_timeout(g, Duration::from_millis(50))
                            .unwrap_or_else(|e| e.into_inner());
                        g = ng;
                    }
                }
                self.duration_ms = (self.api.player_get_length)(self.mp).max(0);
            } else {
                // Ensure player is active before seeking (might be paused or ended)
                let state = (self.api.player_get_state)(self.mp);
                if state == 5 || state == 6 || state == 0 {
                    // Stopped / Ended / NothingSpecial -> restart cleanly
                    let _ = (self.api.player_play)(self.mp);
                } else {
                    (self.api.player_set_pause)(self.mp, 0);
                }
                if self.duration_ms <= 0 {
                    self.duration_ms = (self.api.player_get_length)(self.mp).max(0);
                }
            }

            if cancel.load(Ordering::Acquire) {
                (self.api.player_set_pause)(self.mp, 1);
                return None;
            }

            let effective_target = if self.duration_ms > 0 {
                target_ms.clamp(0, (self.duration_ms - 250).max(0))
            } else {
                target_ms.max(0)
            };

            let cur_t = (self.api.player_get_time)(self.mp);
            let needs_seek = same_video || (cur_t - effective_target).abs() > 2500;

            if needs_seek {
                if let Ok(mut g) = self.sync.slot.lock() {
                    g.rgba = None;
                }
                (self.api.player_set_time)(self.mp, effective_target);

                // Wait until `player_get_time` actually reaches the target window, THEN wait for
                // a fresh decoded frame unlocked after reaching that timestamp (discards stale
                // pre-seek frames still in VLC's decode queue).
                let seek_deadline = Instant::now() + Duration::from_millis(2000);
                let mut reached_at_seq: Option<u64> = None;
                let mut first_seq_after_seek: Option<u64> = None;

                if let Ok(mut g) = self.sync.slot.lock() {
                    let start_seq = g.frame_seq;
                    while Instant::now() < seek_deadline {
                        if cancel.load(Ordering::Acquire) {
                            (self.api.player_set_pause)(self.mp, 1);
                            return None;
                        }
                        let now_t = (self.api.player_get_time)(self.mp);
                        let near_end = self.duration_ms > 0
                            && effective_target >= self.duration_ms - 2500
                            && now_t >= self.duration_ms - 6000;
                        let in_window = (now_t - effective_target).abs() <= 4500 || near_end;

                        if in_window {
                            match reached_at_seq {
                                None => reached_at_seq = Some(g.frame_seq),
                                Some(base) if g.frame_seq > base && g.rgba.is_some() => break,
                                _ => {}
                            }
                        } else if g.frame_seq > start_seq && first_seq_after_seek.is_none() {
                            first_seq_after_seek = Some(g.frame_seq);
                        }

                        let (ng, _) = self
                            .sync
                            .cv
                            .wait_timeout(g, Duration::from_millis(35))
                            .unwrap_or_else(|e| e.into_inner());
                        g = ng;
                    }
                }
            }

            // Pause immediately so the idle preview player consumes ~0% CPU
            (self.api.player_set_pause)(self.mp, 1);
        }

        if cancel.load(Ordering::Acquire) {
            return None;
        }
        self.sync.slot.lock().ok().and_then(|mut g| g.rgba.take())
    }
}

impl Drop for PersistentPreviewSession {
    fn drop(&mut self) {
        self.detach_media();
        unsafe {
            (self.api.video_set_callbacks)(self.mp, None, None, None, std::ptr::null_mut());
            (self.api.player_release)(self.mp);
            (self.api.release_instance)(self.inst);
        }
    }
}

/// Asynchronous seekbar hover thumbnail preview extractor (`160x90`, 2-second buckets)
/// with bounded LRU RAM cache (`300` frames), persistent headless libVLC seeker, and
/// guaranteed synchronous media detachment on `release_video()`.
pub struct PreviewManager {
    cache: HashMap<(String, u64), Arc<ColorImage>>,
    lru_order: VecDeque<(String, u64)>,
    max_cache: usize,
    shared: Arc<(Mutex<PreviewTaskState>, Condvar)>,
    cancel_flag: Arc<AtomicBool>,
    in_flight: Option<(String, u64)>,
    rx: Receiver<PreviewEvent>,
    handle: Option<JoinHandle<()>>,
}

impl PreviewManager {
    pub fn new(vlc_dir: PathBuf, on_wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let shared = Arc::new((
            Mutex::new(PreviewTaskState {
                pending: None,
                release_requested: false,
                media_attached: false,
                running: true,
            }),
            Condvar::new(),
        ));
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();

        let shared_bg = Arc::clone(&shared);
        let cancel_bg = Arc::clone(&cancel_flag);

        let handle = thread::Builder::new()
            .name("fmp-preview-worker".to_string())
            .spawn(move || {
                let mut session: Option<PersistentPreviewSession> = None;

                loop {
                    let (req, do_release) = {
                        let (lock, cv) = &*shared_bg;
                        let mut st = match lock.lock() {
                            Ok(g) => g,
                            Err(_) => break,
                        };
                        while st.running && st.pending.is_none() && !st.release_requested {
                            st = match cv.wait(st) {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                        }
                        if !st.running {
                            break;
                        }
                        if st.release_requested {
                            st.release_requested = false;
                            (None, true)
                        } else {
                            (st.pending.take(), false)
                        }
                    };

                    if do_release {
                        if let Some(ref mut sess) = session {
                            sess.detach_media();
                        }
                        let (lock, cv) = &*shared_bg;
                        if let Ok(mut st) = lock.lock() {
                            st.media_attached = false;
                            cv.notify_all();
                        }
                        continue;
                    }

                    let Some((video_path, bucket_sec)) = req else {
                        continue;
                    };
                    cancel_bg.store(false, Ordering::Release);

                    if session.is_none() {
                        session = PersistentPreviewSession::new(&vlc_dir);
                    }
                    let Some(ref mut sess) = session else {
                        continue;
                    };

                    {
                        let (lock, _) = &*shared_bg;
                        if let Ok(mut st) = lock.lock() {
                            st.media_attached = true;
                        }
                    }

                    if let Some(rgba) =
                        sess.capture_at(&video_path, (bucket_sec * 1000) as i64, &cancel_bg)
                    {
                        if !cancel_bg.load(Ordering::Acquire) {
                            let color_img = ColorImage::from_rgba_unmultiplied(
                                [PREVIEW_W as usize, PREVIEW_H as usize],
                                &rgba,
                            );
                            let _ = tx.send(PreviewEvent {
                                norm_key: normalize_path_key(&video_path),
                                bucket_sec,
                                image: Arc::new(color_img),
                            });
                            on_wake();
                        }
                    }
                }

                // Cleanly drop persistent libVLC session before thread exit
                drop(session);
                let (lock, cv) = &*shared_bg;
                if let Ok(mut st) = lock.lock() {
                    st.media_attached = false;
                    cv.notify_all();
                }
            })
            .ok();

        Self {
            cache: HashMap::new(),
            lru_order: VecDeque::new(),
            max_cache: 300,
            shared,
            cancel_flag,
            in_flight: None,
            rx,
            handle,
        }
    }

    pub fn bucket_for_ms(ms: i64) -> u64 {
        let clamped = ms.max(0) as f64;
        ((clamped / 2000.0).round() as u64) * 2
    }

    pub fn poll_completed(&mut self) {
        while let Ok(ev) = self.rx.try_recv() {
            let key = (ev.norm_key, ev.bucket_sec);
            if self.in_flight.as_ref() == Some(&key) {
                self.in_flight = None;
            }
            if !self.cache.contains_key(&key) {
                self.lru_order.push_back(key.clone());
                while self.lru_order.len() > self.max_cache {
                    if let Some(evicted) = self.lru_order.pop_front() {
                        self.cache.remove(&evicted);
                    }
                }
            }
            self.cache.insert(key, ev.image);
        }
    }

    pub fn get_or_request(&mut self, video_path: &Path, hover_ms: i64) -> Option<Arc<ColorImage>> {
        self.poll_completed();
        let bucket = Self::bucket_for_ms(hover_ms);
        let norm = normalize_path_key(video_path);
        let key = (norm.clone(), bucket);

        if let Some(found) = self.cache.get(&key) {
            return Some(Arc::clone(found));
        }

        if self.in_flight.as_ref() != Some(&key) {
            // Cancel any older in-flight seek immediately so rapid scrubbing jumps straight to latest cursor
            self.cancel_flag.store(true, Ordering::Release);
            self.in_flight = Some(key);
            let (lock, cv) = &*self.shared;
            if let Ok(mut st) = lock.lock() {
                st.pending = Some((video_path.to_path_buf(), bucket));
                cv.notify_one();
            }
        }
        None
    }

    /// Synchronously detach the preview worker's media handle so Windows releases any file lock
    /// before renaming or deleting the video file.
    pub fn release_video(&mut self, video_path: Option<&Path>) {
        self.cancel_flag.store(true, Ordering::Release);
        self.in_flight = None;

        let (lock, cv) = &*self.shared;
        if let Ok(mut st) = lock.lock() {
            st.pending = None;
            if st.media_attached {
                st.release_requested = true;
                cv.notify_all();
                let deadline = Instant::now() + Duration::from_millis(800);
                while st.media_attached && Instant::now() < deadline {
                    let (ng, _) = cv
                        .wait_timeout(st, Duration::from_millis(40))
                        .unwrap_or_else(|e| e.into_inner());
                    st = ng;
                }
            }
        }

        if let Some(p) = video_path {
            let target = normalize_path_key(p);
            self.cache.retain(|(k, _), _| k != &target);
            self.lru_order.retain(|(k, _)| k != &target);
        }
    }

    pub fn stop(&mut self) {
        self.release_video(None);
        let (lock, cv) = &*self.shared;
        if let Ok(mut st) = lock.lock() {
            st.running = false;
            cv.notify_all();
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for PreviewManager {
    fn drop(&mut self) {
        self.stop();
    }
}
