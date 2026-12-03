use std::ffi::{c_char, c_int, c_uint, c_void, CString};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::config::VALID_VIDEO_EXTENSIONS;
use crate::player::vlc_ffi::{libvlc_instance_t, libvlc_media_player_t, VlcApi};
use crate::security::{get_safe_vlc_args, sanitize_for_log, validate_media_input};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerState {
    Idle,
    Opening,
    Buffering,
    Playing,
    Paused,
    Stopped,
    Ended,
    Error,
}

impl PlayerState {
    fn from_vlc_code(code: c_int) -> Self {
        match code {
            1 => Self::Opening,
            2 => Self::Buffering,
            3 => Self::Playing,
            4 => Self::Paused,
            5 => Self::Stopped,
            6 => Self::Ended,
            7 => Self::Error,
            _ => Self::Idle,
        }
    }
}

/// A selectable audio or subtitle track reported by libVLC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackOption {
    pub id: i32,
    pub name: String,
}

/// A chapter marker (e.g. Opening, Part A, Ending) inside a media container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChapterMarker {
    pub start_ms: i64,
    pub duration_ms: i64,
    pub name: String,
}

/// Decoded RGBA video frame snapshot ready for GPU texture upload.
#[derive(Clone)]
pub struct FrameSnapshot {
    pub seq: u64,
    pub width: usize,
    pub height: usize,
    pub rgba: Arc<Vec<u8>>,
}

struct SharedFrameBuffer {
    decode_scratch: Vec<u8>,
    ready_rgba: Arc<Vec<u8>>,
    back_rgba: Arc<Vec<u8>>,
    width: usize,
    height: usize,
    src_w: usize,
    src_h: usize,
}

struct FrameSink {
    inner: Mutex<SharedFrameBuffer>,
    seq: AtomicU64,
    repaint_cb: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

impl FrameSink {
    fn new() -> Self {
        Self {
            inner: Mutex::new(SharedFrameBuffer {
                decode_scratch: vec![0u8; 64 * 64 * 4],
                ready_rgba: Arc::new(Vec::new()),
                back_rgba: Arc::new(Vec::new()),
                width: 0,
                height: 0,
                src_w: 0,
                src_h: 0,
            }),
            seq: AtomicU64::new(0),
            repaint_cb: Mutex::new(None),
        }
    }

    fn clear_frame(&self) {
        if let Ok(mut g) = self.inner.lock() {
            g.ready_rgba = Arc::new(Vec::new());
            g.back_rgba = Arc::new(Vec::new());
            g.width = 0;
            g.height = 0;
        }
        self.seq.fetch_add(1, Ordering::Release);
    }
}

unsafe extern "C" fn vmem_format_setup(
    opaque: *mut *mut c_void,
    chroma: *mut c_char,
    width: *mut c_uint,
    height: *mut c_uint,
    pitches: *mut c_uint,
    lines: *mut c_uint,
) -> c_uint {
    if opaque.is_null() || (*opaque).is_null() {
        return 0;
    }
    let sink = &*((*opaque) as *const FrameSink);

    let src_w = (*width).max(2) as f64;
    let src_h = (*height).max(2) as f64;

    // Keep 1:1 native decoder surface dimensions up to 2560x1600 so 1080p/1440p H.264/HEVC surfaces
    // with macroblock padding (e.g., 1920x1090 for 1920x1080) are NEVER scaled down to 1902x1080!
    // Only downscale ultra-high-res (4K/8K) surfaces above 2560x1600 to bound RAM/CPU.
    let scale = if src_w <= 2560.0 && src_h <= 1600.0 {
        1.0
    } else {
        (2560.0 / src_w).min(1440.0 / src_h).min(1.0)
    };
    let out_w = if (scale - 1.0).abs() < 1e-6 {
        (*width).max(2) as usize
    } else {
        (((src_w * scale).round() as u32).max(2) & !1) as usize
    };
    let out_h = if (scale - 1.0).abs() < 1e-6 {
        (*height).max(2) as usize
    } else {
        (((src_h * scale).round() as u32).max(2) & !1) as usize
    };

    // Request 32-bit BGRA (`RV32`) from libVLC
    let rv32 = b"RV32";
    std::ptr::copy_nonoverlapping(rv32.as_ptr() as *const c_char, chroma, 4);

    *width = out_w as c_uint;
    *height = out_h as c_uint;
    *pitches = (out_w * 4) as c_uint;
    *lines = out_h as c_uint;

    if let Ok(mut guard) = sink.inner.lock() {
        let needed = out_w.saturating_mul(out_h).saturating_mul(4);
        guard.decode_scratch.resize(needed, 0);
        guard.width = out_w;
        guard.height = out_h;
        guard.src_w = (*width).max(1) as usize;
        guard.src_h = (*height).max(1) as usize;
        if (scale - 1.0).abs() >= 1e-6 {
            guard.src_w = src_w as usize;
            guard.src_h = src_h as usize;
        }
    }

    1
}

unsafe extern "C" fn vmem_format_cleanup(_opaque: *mut c_void) {}

unsafe extern "C" fn vmem_lock(opaque: *mut c_void, planes: *mut *mut c_void) -> *mut c_void {
    if opaque.is_null() || planes.is_null() {
        return std::ptr::null_mut();
    }
    let sink = &*(opaque as *const FrameSink);
    if let Ok(mut guard) = sink.inner.lock() {
        if guard.decode_scratch.is_empty() {
            guard.decode_scratch.resize(16, 0);
        }
        *planes = guard.decode_scratch.as_mut_ptr() as *mut c_void;
    }
    std::ptr::null_mut()
}

unsafe extern "C" fn vmem_unlock(
    opaque: *mut c_void,
    _picture: *mut c_void,
    _planes: *const *mut c_void,
) {
    if opaque.is_null() {
        return;
    }
    let sink = &*(opaque as *const FrameSink);
    if let Ok(mut guard) = sink.inner.lock() {
        let w = guard.width;
        let h = guard.height;
        let total = w.saturating_mul(h).saturating_mul(4);
        if w > 0 && h > 0 && guard.decode_scratch.len() >= total {
            // Ping-pong double buffer: reuse `back_rgba` allocation when uniquely owned (zero alloc/frame!)
            let mut next_arc = std::mem::replace(&mut guard.back_rgba, Arc::new(Vec::new()));
            let dst_buf = match Arc::get_mut(&mut next_arc) {
                Some(v) => {
                    if v.len() != total {
                        v.resize(total, 0);
                    }
                    v
                }
                None => {
                    next_arc = Arc::new(vec![0u8; total]);
                    Arc::get_mut(&mut next_arc).unwrap()
                }
            };
            // Convert libVLC little-endian RV32 (BGRA) -> RGBA for GPU texture upload
            for (src, dst) in guard.decode_scratch[..total]
                .chunks_exact(4)
                .zip(dst_buf.chunks_exact_mut(4))
            {
                dst[0] = src[2];
                dst[1] = src[1];
                dst[2] = src[0];
                dst[3] = 255;
            }
            let prev_ready = std::mem::replace(&mut guard.ready_rgba, next_arc);
            guard.back_rgba = prev_ready;
            sink.seq.fetch_add(1, Ordering::Release);
        }
    }
}

unsafe extern "C" fn vmem_display(opaque: *mut c_void, _picture: *mut c_void) {
    if opaque.is_null() {
        return;
    }
    let sink = &*(opaque as *const FrameSink);
    if let Ok(cb_guard) = sink.repaint_cb.lock() {
        if let Some(ref cb) = *cb_guard {
            cb();
        }
    }
}

/// Safe Rust controller around `libVLC` managing media loading, playback state,
/// seeking, audio volume/mute, speed (`0.25x..=4.0x`), file-handle release, and GPU frame delivery.
pub struct MediaEngine {
    api: Option<&'static VlcApi>,
    instance: *mut libvlc_instance_t,
    player: *mut libvlc_media_player_t,
    sink: Box<FrameSink>,
    volume: i32,
    muted: bool,
    rate: f32,
    init_error: Option<String>,
}

// SAFETY: `libvlc_instance_t` and `libvlc_media_player_t` are internally thread-safe in libVLC,
// and `FrameSink` synchronizes frame buffers with `Mutex` + `AtomicU64`.
unsafe impl Send for MediaEngine {}

impl MediaEngine {
    pub fn new(vlc_dir: &Path) -> Self {
        let sink = Box::new(FrameSink::new());

        let api = match VlcApi::global(vlc_dir) {
            Ok(api) => api,
            Err(err) => {
                tracing::error!("libVLC unavailable: {}", sanitize_for_log(&err));
                return Self {
                    api: None,
                    instance: std::ptr::null_mut(),
                    player: std::ptr::null_mut(),
                    sink,
                    volume: 100,
                    muted: false,
                    rate: 1.0,
                    init_error: Some(err),
                };
            }
        };

        let c_args: Vec<CString> = get_safe_vlc_args()
            .into_iter()
            .filter_map(|s| CString::new(s).ok())
            .collect();
        let c_ptrs: Vec<*const c_char> = c_args.iter().map(|s| s.as_ptr()).collect();

        // SAFETY: `c_ptrs` points to valid NUL-terminated C strings outliving `libvlc_new`.
        let instance = unsafe {
            let inst = (api.new_instance)(c_ptrs.len() as c_int, c_ptrs.as_ptr());
            if inst.is_null() {
                (api.new_instance)(0, std::ptr::null())
            } else {
                inst
            }
        };

        if instance.is_null() {
            return Self {
                api: Some(api),
                instance: std::ptr::null_mut(),
                player: std::ptr::null_mut(),
                sink,
                volume: 100,
                muted: false,
                rate: 1.0,
                init_error: Some("Không thể khởi tạo phiên làm việc libVLC.".to_string()),
            };
        }

        // SAFETY: `instance` is non-null; `sink_ptr` points to heap-pinned `Box<FrameSink>`
        // which outlives `player` (we stop & release `player` before dropping `sink` in `Drop`).
        let player = unsafe { (api.player_new)(instance) };
        if !player.is_null() {
            let sink_ptr = (&*sink as *const FrameSink) as *mut c_void;
            unsafe {
                (api.video_set_mouse_input)(player, 0);
                (api.video_set_key_input)(player, 0);
                (api.video_set_callbacks)(
                    player,
                    Some(vmem_lock),
                    Some(vmem_unlock),
                    Some(vmem_display),
                    sink_ptr,
                );
                (api.video_set_format_callbacks)(
                    player,
                    Some(vmem_format_setup),
                    Some(vmem_format_cleanup),
                );
            }
        }

        Self {
            api: Some(api),
            instance,
            player,
            sink,
            volume: 100,
            muted: false,
            rate: 1.0,
            init_error: if player.is_null() {
                Some("Không thể khởi tạo bộ giải mã media player.".to_string())
            } else {
                None
            },
        }
    }

    pub fn is_available(&self) -> bool {
        self.api.is_some() && !self.player.is_null()
    }

    pub fn init_error(&self) -> Option<&str> {
        self.init_error.as_deref()
    }

    pub fn set_repaint_callback(&self, cb: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut guard) = self.sink.repaint_cb.lock() {
            *guard = Some(cb);
        }
    }

    /// Return the latest decoded RGBA frame regardless of `last_seen_seq` (used for clean native screenshots).
    pub fn latest_frame_snapshot(&self) -> Option<FrameSnapshot> {
        self.poll_frame(0)
    }

    /// Return the latest decoded RGBA frame if `seq` has advanced beyond `last_seen_seq`,
    /// cropping any codec macroblock alignment padding lines reported outside `video_dimensions()`.
    pub fn poll_frame(&self, last_seen_seq: u64) -> Option<FrameSnapshot> {
        let cur_seq = self.sink.seq.load(Ordering::Acquire);
        if cur_seq == 0 || cur_seq == last_seen_seq {
            return None;
        }
        let visible = self.video_dimensions();
        let guard = self.sink.inner.lock().ok()?;
        if guard.width == 0 || guard.height == 0 || guard.ready_rgba.is_empty() {
            return None;
        }

        if let Some((vw, vh)) = visible {
            let sw = guard.src_w.max(1) as f64;
            let sh = guard.src_h.max(1) as f64;
            let vis_w = ((vw as f64 * guard.width as f64) / sw)
                .round()
                .clamp(1.0, guard.width as f64) as usize;
            let vis_h = ((vh as f64 * guard.height as f64) / sh)
                .round()
                .clamp(1.0, guard.height as f64) as usize;
            if vis_w < guard.width || vis_h < guard.height {
                let mut cropped = Vec::with_capacity(vis_w * vis_h * 4);
                let src_stride = guard.width * 4;
                let dst_row = vis_w * 4;
                for row in 0..vis_h {
                    let start = row * src_stride;
                    cropped.extend_from_slice(&guard.ready_rgba[start..start + dst_row]);
                }
                return Some(FrameSnapshot {
                    seq: cur_seq,
                    width: vis_w,
                    height: vis_h,
                    rgba: Arc::new(cropped),
                });
            }
        }

        Some(FrameSnapshot {
            seq: cur_seq,
            width: guard.width,
            height: guard.height,
            rgba: Arc::clone(&guard.ready_rgba),
        })
    }

    /// Query display dimensions from libVLC (used for exact SAR/DAR aspect ratio rendering).
    pub fn video_dimensions(&self) -> Option<(u32, u32)> {
        let api = self.api?;
        if self.player.is_null() {
            return None;
        }
        let mut w: c_uint = 0;
        let mut h: c_uint = 0;
        // SAFETY: Valid pointers `w` and `h` passed to `libvlc_video_get_size`.
        let rc = unsafe { (api.video_get_size)(self.player, 0, &mut w, &mut h) };
        if rc == 0 && w > 0 && h > 0 {
            Some((w, h))
        } else {
            None
        }
    }

    /// Validate `file_path` and load it into the libVLC media player.
    pub fn load_media(&mut self, file_path: &Path) -> Result<(), String> {
        let safe_path = validate_media_input(&file_path.to_string_lossy(), VALID_VIDEO_EXTENSIONS)
            .map_err(|e| e.to_string())?;

        let api = self
            .api
            .ok_or_else(|| self.init_error.clone().unwrap_or_else(|| "libVLC unavailable".into()))?;
        if self.instance.is_null() || self.player.is_null() {
            return Err("Bộ phát libVLC chưa sẵn sàng.".to_string());
        }

        let path_str = safe_path.to_string_lossy();
        let c_path = CString::new(path_str.as_bytes())
            .map_err(|_| "Đường dẫn chứa ký tự NUL không hợp lệ.".to_string())?;

        // SAFETY: `c_path` is a valid UTF-8 CString; `media` is attached to `player` and immediately released
        // (`player` retains its own internal refcount in libVLC).
        unsafe {
            (api.player_stop)(self.player);
            let media = (api.media_new_path)(self.instance, c_path.as_ptr());
            if media.is_null() {
                return Err("libVLC không thể mở tệp video này.".to_string());
            }
            (api.player_set_media)(self.player, media);
            (api.media_release)(media);

            (api.video_set_mouse_input)(self.player, 0);
            (api.video_set_key_input)(self.player, 0);
        }

        self.apply_rate_and_volume();
        Ok(())
    }

    fn apply_rate_and_volume(&mut self) {
        let Some(api) = self.api else { return };
        if self.player.is_null() {
            return;
        }
        let effective_vol = if self.muted { 0 } else { self.volume };
        // SAFETY: `self.player` is valid.
        unsafe {
            let _ = (api.player_set_rate)(self.player, self.rate);
            let _ = (api.audio_set_volume)(self.player, effective_vol);
            (api.audio_set_mute)(self.player, i32::from(self.muted));
        }
    }

    pub fn play(&mut self) -> bool {
        let Some(api) = self.api else { return false };
        if self.player.is_null() {
            return false;
        }
        // SAFETY: `self.player` is valid.
        let rc = unsafe { (api.player_play)(self.player) };
        self.apply_rate_and_volume();
        rc == 0
    }

    pub fn pause(&self) {
        let Some(api) = self.api else { return };
        if self.player.is_null() {
            return;
        }
        // SAFETY: `self.player` is valid; `set_pause(1)` deterministically pauses without toggling play.
        unsafe {
            (api.player_set_pause)(self.player, 1);
        }
    }

    pub fn toggle_play(&mut self) -> bool {
        if self.is_playing() {
            self.pause();
            false
        } else {
            self.play();
            true
        }
    }

    pub fn stop(&self) {
        let Some(api) = self.api else { return };
        if !self.player.is_null() {
            // SAFETY: `self.player` is valid.
            unsafe {
                (api.player_stop)(self.player);
            }
        }
    }

    /// Completely stop playback and detach the media handle so Windows releases any file lock
    /// prior to renaming or moving the video file to the Recycle Bin.
    pub fn release_media(&self) {
        if let Some(api) = self.api {
            if !self.player.is_null() {
                // SAFETY: `self.player` is valid; passing null detaches current `libvlc_media_t`.
                unsafe {
                    (api.player_stop)(self.player);
                    (api.player_set_media)(self.player, std::ptr::null_mut());
                }
            }
        }
        self.sink.clear_frame();
    }

    pub fn is_playing(&self) -> bool {
        let Some(api) = self.api else { return false };
        if self.player.is_null() {
            return false;
        }
        // SAFETY: `self.player` is valid.
        unsafe { (api.player_is_playing)(self.player) != 0 }
    }

    pub fn state(&self) -> PlayerState {
        let Some(api) = self.api else {
            return PlayerState::Idle;
        };
        if self.player.is_null() {
            return PlayerState::Idle;
        }
        // SAFETY: `self.player` is valid.
        let code = unsafe { (api.player_get_state)(self.player) };
        PlayerState::from_vlc_code(code)
    }

    pub fn time_ms(&self) -> i64 {
        let Some(api) = self.api else { return 0 };
        if self.player.is_null() {
            return 0;
        }
        // SAFETY: `self.player` is valid.
        unsafe { (api.player_get_time)(self.player).max(0) }
    }

    pub fn set_time_ms(&self, ms: i64) {
        let Some(api) = self.api else { return };
        if self.player.is_null() {
            return;
        }
        // SAFETY: `self.player` is valid.
        unsafe {
            (api.player_set_time)(self.player, ms.max(0));
        }
    }

    pub fn length_ms(&self) -> i64 {
        let Some(api) = self.api else { return 0 };
        if self.player.is_null() {
            return 0;
        }
        // SAFETY: `self.player` is valid.
        unsafe { (api.player_get_length)(self.player).max(0) }
    }

    pub fn seek_relative_secs(&self, delta_secs: f64) {
        let total = self.length_ms();
        if total > 0 {
            let cur = self.time_ms();
            let target = (cur + (delta_secs * 1000.0).round() as i64).clamp(0, total);
            self.set_time_ms(target);
        }
    }

    pub fn seek_percentage(&self, pct_0_to_1: f32) {
        let Some(api) = self.api else { return };
        if !self.player.is_null() && self.length_ms() > 0 {
            let clamped = pct_0_to_1.clamp(0.0, 1.0);
            // SAFETY: `self.player` is valid.
            unsafe {
                (api.player_set_position)(self.player, clamped);
            }
        }
    }

    pub fn volume(&self) -> i32 {
        self.volume
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    pub fn set_volume(&mut self, vol: i32) {
        self.volume = vol.clamp(0, 100);
        if let Some(api) = self.api {
            if !self.player.is_null() {
                let effective = if self.muted { 0 } else { self.volume };
                // SAFETY: `self.player` is valid.
                unsafe {
                    let _ = (api.audio_set_volume)(self.player, effective);
                }
            }
        }
    }

    pub fn change_volume_relative(&mut self, delta: i32) {
        self.set_volume(self.volume + delta);
    }

    pub fn toggle_mute(&mut self) -> bool {
        self.muted = !self.muted;
        if let Some(api) = self.api {
            if !self.player.is_null() {
                let effective = if self.muted { 0 } else { self.volume };
                // SAFETY: `self.player` is valid.
                unsafe {
                    (api.audio_set_mute)(self.player, i32::from(self.muted));
                    let _ = (api.audio_set_volume)(self.player, effective);
                }
            }
        }
        self.muted
    }

    pub fn rate(&self) -> f32 {
        self.rate
    }

    pub fn set_rate(&mut self, new_rate: f32) {
        let rounded = ((new_rate * 100.0).round() / 100.0).clamp(0.25, 4.0);
        self.rate = rounded;
        if let Some(api) = self.api {
            if !self.player.is_null() {
                // SAFETY: `self.player` is valid.
                unsafe {
                    let _ = (api.player_set_rate)(self.player, self.rate);
                }
            }
        }
    }

    pub fn adjust_rate(&mut self, delta: f32) {
        self.set_rate(self.rate + delta);
    }

    /// List available audio tracks for the currently playing media.
    pub fn audio_tracks(&self) -> Vec<TrackOption> {
        let Some(api) = self.api else {
            return Vec::new();
        };
        if self.player.is_null() {
            return Vec::new();
        }
        let (Some(get_desc), Some(release)) = (
            api.audio_get_track_description,
            api.track_description_list_release,
        ) else {
            return Vec::new();
        };
        // SAFETY: `self.player` is valid; list head is freed immediately via `release`.
        unsafe {
            let head = get_desc(self.player);
            let tracks = collect_track_descriptions(head);
            if !head.is_null() {
                release(head);
            }
            tracks
        }
    }

    pub fn current_audio_track(&self) -> i32 {
        let Some(api) = self.api else {
            return -1;
        };
        if self.player.is_null() {
            return -1;
        }
        let Some(get_track) = api.audio_get_track else {
            return -1;
        };
        // SAFETY: `self.player` is valid.
        unsafe { get_track(self.player) }
    }

    pub fn set_audio_track(&mut self, track_id: i32) {
        if let Some(api) = self.api {
            if !self.player.is_null() {
                if let Some(set_track) = api.audio_set_track {
                    // SAFETY: `self.player` is valid.
                    unsafe {
                        let _ = set_track(self.player, track_id);
                    }
                }
            }
        }
    }

    /// List available subtitle (SPU) tracks for the currently playing media.
    pub fn subtitle_tracks(&self) -> Vec<TrackOption> {
        let Some(api) = self.api else {
            return Vec::new();
        };
        if self.player.is_null() {
            return Vec::new();
        }
        let (Some(get_desc), Some(release)) = (
            api.video_get_spu_description,
            api.track_description_list_release,
        ) else {
            return Vec::new();
        };
        // SAFETY: `self.player` is valid; list head is freed immediately via `release`.
        unsafe {
            let head = get_desc(self.player);
            let tracks = collect_track_descriptions(head);
            if !head.is_null() {
                release(head);
            }
            tracks
        }
    }

    pub fn current_subtitle_track(&self) -> i32 {
        let Some(api) = self.api else {
            return -1;
        };
        if self.player.is_null() {
            return -1;
        }
        let Some(get_spu) = api.video_get_spu else {
            return -1;
        };
        // SAFETY: `self.player` is valid.
        unsafe { get_spu(self.player) }
    }

    pub fn set_subtitle_track(&mut self, track_id: i32) {
        if let Some(api) = self.api {
            if !self.player.is_null() {
                if let Some(set_spu) = api.video_set_spu {
                    // SAFETY: `self.player` is valid.
                    unsafe {
                        let _ = set_spu(self.player, track_id);
                    }
                }
            }
        }
    }

    /// Current subtitle sync delay in milliseconds.
    pub fn subtitle_delay_ms(&self) -> i64 {
        let Some(api) = self.api else {
            return 0;
        };
        if self.player.is_null() {
            return 0;
        }
        let Some(get_delay) = api.video_get_spu_delay else {
            return 0;
        };
        // libVLC returns delay in microseconds
        unsafe { get_delay(self.player) / 1000 }
    }

    pub fn set_subtitle_delay_ms(&mut self, delay_ms: i64) {
        if let Some(api) = self.api {
            if !self.player.is_null() {
                if let Some(set_delay) = api.video_set_spu_delay {
                    let clamped_us = delay_ms.clamp(-60_000, 60_000) * 1000;
                    // SAFETY: `self.player` is valid.
                    unsafe {
                        let _ = set_delay(self.player, clamped_us);
                    }
                }
            }
        }
    }

    /// Load and select an external subtitle file (`.srt`, `.ass`, `.ssa`, `.vtt`, `.sub`).
    pub fn add_subtitle_file(&mut self, path: &Path) -> Result<(), String> {
        let Some(api) = self.api else {
            return Err("libVLC chưa sẵn sàng.".to_string());
        };
        if self.player.is_null() {
            return Err("Chưa có trình phát đang hoạt động.".to_string());
        }
        let Some(add_slave) = api.player_add_slave else {
            return Err("Phiên bản libVLC không hỗ trợ nạp phụ đề ngoài.".to_string());
        };
        if !path.is_file() {
            return Err("Tệp phụ đề không tồn tại.".to_string());
        }
        let uri = path_to_file_uri(path);
        let c_uri = CString::new(uri).map_err(|_| "Đường dẫn phụ đề không hợp lệ.".to_string())?;
        // libvlc_media_slave_type_subtitle = 0
        let rc = unsafe { add_slave(self.player, 0, c_uri.as_ptr(), true) };
        if rc == 0 {
            Ok(())
        } else {
            Err("Không thể nạp tệp phụ đề này.".to_string())
        }
    }

    /// Return chapter markers (e.g. Opening / Part A / Ending) for the current media.
    pub fn chapter_markers(&self) -> Vec<ChapterMarker> {
        let Some(api) = self.api else {
            return Vec::new();
        };
        if self.player.is_null() {
            return Vec::new();
        }
        let (Some(get_ch), Some(release_ch)) = (
            api.player_get_full_chapter_descriptions,
            api.chapter_descriptions_release,
        ) else {
            return Vec::new();
        };
        let mut raw_ptr: *mut *mut crate::player::vlc_ffi::LibVlcChapterDescription =
            std::ptr::null_mut();
        // SAFETY: `self.player` is valid; returned array is freed via `release_ch`.
        unsafe {
            let count = get_ch(self.player, -1, &mut raw_ptr);
            if count <= 0 || raw_ptr.is_null() {
                return Vec::new();
            }
            let slice = std::slice::from_raw_parts(raw_ptr, count as usize);
            let mut out = Vec::with_capacity(count as usize);
            for (idx, &ch_ptr) in slice.iter().enumerate() {
                if ch_ptr.is_null() {
                    continue;
                }
                let ch = &*ch_ptr;
                let name = if ch.psz_name.is_null() {
                    format!("Chương {}", idx + 1)
                } else {
                    std::ffi::CStr::from_ptr(ch.psz_name)
                        .to_string_lossy()
                        .trim()
                        .to_string()
                };
                out.push(ChapterMarker {
                    start_ms: ch.i_time_offset.max(0),
                    duration_ms: ch.i_duration.max(0),
                    name: if name.is_empty() {
                        format!("Chương {}", idx + 1)
                    } else {
                        name
                    },
                });
            }
            release_ch(raw_ptr, count as c_uint);
            out
        }
    }
}

unsafe fn collect_track_descriptions(
    mut cur: *mut crate::player::vlc_ffi::LibVlcTrackDescription,
) -> Vec<TrackOption> {
    let mut out = Vec::new();
    let mut safety_limit = 64usize;
    while !cur.is_null() && safety_limit > 0 {
        safety_limit -= 1;
        let item = &*cur;
        let name = if item.psz_name.is_null() {
            format!("Track {}", item.i_id)
        } else {
            std::ffi::CStr::from_ptr(item.psz_name)
                .to_string_lossy()
                .trim()
                .to_string()
        };
        out.push(TrackOption {
            id: item.i_id,
            name: if item.i_id == -1 {
                "Tắt".to_string()
            } else if name.is_empty() {
                format!("Track {}", item.i_id)
            } else {
                name
            },
        });
        cur = item.p_next;
    }
    out
}

fn path_to_file_uri(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let trimmed = raw.trim_start_matches('/');
    let mut encoded = String::with_capacity(trimmed.len() + 16);
    encoded.push_str("file:///");
    for b in trimmed.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' | b':' => {
                encoded.push(b as char);
            }
            _ => {
                encoded.push_str(&format!("%{b:02X}"));
            }
        }
    }
    encoded
}

impl Drop for MediaEngine {
    fn drop(&mut self) {
        if let Some(api) = self.api {
            // SAFETY: Stop and release `player` BEFORE `self.sink` drops so libVLC vmem callbacks
            // are guaranteed quiescent before freeing `FrameSink`.
            unsafe {
                if !self.player.is_null() {
                    (api.player_stop)(self.player);
                    (api.video_set_callbacks)(
                        self.player,
                        None,
                        None,
                        None,
                        std::ptr::null_mut(),
                    );
                    (api.player_release)(self.player);
                    self.player = std::ptr::null_mut();
                }
                if !self.instance.is_null() {
                    (api.release_instance)(self.instance);
                    self.instance = std::ptr::null_mut();
                }
            }
        }
    }
}
