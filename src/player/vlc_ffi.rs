#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_uint, c_void};
use std::path::Path;
use std::sync::OnceLock;

use crate::security::integrity::verify_contained_file;
use crate::security::privacy::sanitize_for_log;

pub enum libvlc_instance_t {}
pub enum libvlc_media_t {}
pub enum libvlc_media_player_t {}

pub type libvlc_video_lock_cb =
    unsafe extern "C" fn(opaque: *mut c_void, planes: *mut *mut c_void) -> *mut c_void;
pub type libvlc_video_unlock_cb =
    unsafe extern "C" fn(opaque: *mut c_void, picture: *mut c_void, planes: *const *mut c_void);
pub type libvlc_video_display_cb =
    unsafe extern "C" fn(opaque: *mut c_void, picture: *mut c_void);
pub type libvlc_video_format_cb = unsafe extern "C" fn(
    opaque: *mut *mut c_void,
    chroma: *mut c_char,
    width: *mut c_uint,
    height: *mut c_uint,
    pitches: *mut c_uint,
    lines: *mut c_uint,
) -> c_uint;
pub type libvlc_video_cleanup_cb = unsafe extern "C" fn(opaque: *mut c_void);
pub type libvlc_audio_play_cb =
    unsafe extern "C" fn(data: *mut c_void, samples: *const c_void, count: c_uint, pts: i64);
pub type libvlc_audio_pause_cb = unsafe extern "C" fn(data: *mut c_void, pts: i64);
pub type libvlc_audio_resume_cb = unsafe extern "C" fn(data: *mut c_void, pts: i64);
pub type libvlc_audio_flush_cb = unsafe extern "C" fn(data: *mut c_void, pts: i64);
pub type libvlc_audio_drain_cb = unsafe extern "C" fn(data: *mut c_void);

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct LibVlcAudioTrack {
    pub i_channels: c_uint,
    pub i_rate: c_uint,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct LibVlcVideoTrack {
    pub i_height: c_uint,
    pub i_width: c_uint,
    pub i_sar_num: c_uint,
    pub i_sar_den: c_uint,
    pub i_frame_rate_num: c_uint,
    pub i_frame_rate_den: c_uint,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct LibVlcTrackDescription {
    pub i_id: c_int,
    pub psz_name: *const c_char,
    pub p_next: *mut LibVlcTrackDescription,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct LibVlcChapterDescription {
    pub i_time_offset: i64,
    pub i_duration: i64,
    pub psz_name: *const c_char,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct LibVlcMediaTrack {
    pub i_codec: u32,
    pub i_original_fourcc: u32,
    pub i_id: c_int,
    pub i_type: c_int, // -1 unknown, 0 audio, 1 video, 2 text
    pub i_profile: c_int,
    pub i_level: c_int,
    pub u_ptr: *const c_void,
    pub i_bitrate: c_uint,
    pub psz_language: *const c_char,
    pub psz_description: *const c_char,
}

/// Verified dynamic function table for `libvlc.dll` on Windows x64.
/// Eliminates compile-time `.lib` SDK requirements while enforcing strict path containment
/// and safe `LOAD_WITH_ALTERED_SEARCH_PATH` loading to prevent DLL hijacking.
pub struct VlcApi {
    pub new_instance:
        unsafe extern "C" fn(argc: c_int, argv: *const *const c_char) -> *mut libvlc_instance_t,
    pub release_instance: unsafe extern "C" fn(p_instance: *mut libvlc_instance_t),
    pub media_new_path: unsafe extern "C" fn(
        p_instance: *mut libvlc_instance_t,
        path: *const c_char,
    ) -> *mut libvlc_media_t,
    pub media_release: unsafe extern "C" fn(p_md: *mut libvlc_media_t),
    pub media_add_option:
        Option<unsafe extern "C" fn(p_md: *mut libvlc_media_t, psz_options: *const c_char)>,
    pub media_get_duration: unsafe extern "C" fn(p_md: *mut libvlc_media_t) -> i64,
    pub media_parse_with_options: Option<
        unsafe extern "C" fn(
            p_md: *mut libvlc_media_t,
            parse_flag: c_int,
            timeout: c_int,
        ) -> c_int,
    >,
    pub media_get_parsed_status: Option<unsafe extern "C" fn(p_md: *mut libvlc_media_t) -> c_int>,
    pub media_tracks_get: Option<
        unsafe extern "C" fn(
            p_md: *mut libvlc_media_t,
            tracks: *mut *mut *mut LibVlcMediaTrack,
        ) -> c_uint,
    >,
    pub media_tracks_release:
        Option<unsafe extern "C" fn(p_tracks: *mut *mut LibVlcMediaTrack, i_count: c_uint)>,

    pub player_new:
        unsafe extern "C" fn(p_instance: *mut libvlc_instance_t) -> *mut libvlc_media_player_t,
    pub player_release: unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t),
    pub player_set_media:
        unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t, p_md: *mut libvlc_media_t),
    pub player_set_hwnd:
        unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t, drawable: *mut c_void),
    pub player_play: unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t) -> c_int,
    pub player_set_pause: unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t, do_pause: c_int),
    pub player_pause: unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t),
    pub player_stop: unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t),
    pub player_is_playing: unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t) -> c_int,
    pub player_get_state: unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t) -> c_int,
    pub player_get_time: unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t) -> i64,
    pub player_set_time: unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t, i_time: i64),
    pub player_get_length: unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t) -> i64,
    pub player_set_position: unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t, f_pos: f32),
    pub player_get_rate: unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t) -> f32,
    pub player_set_rate: unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t, rate: f32) -> c_int,

    pub audio_set_volume:
        unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t, i_volume: c_int) -> c_int,
    pub audio_set_mute: unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t, status: c_int),
    pub audio_get_track_description: Option<
        unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t) -> *mut LibVlcTrackDescription,
    >,
    pub audio_get_track:
        Option<unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t) -> c_int>,
    pub audio_set_track:
        Option<unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t, i_track: c_int) -> c_int>,
    pub audio_set_callbacks: Option<
        unsafe extern "C" fn(
            mp: *mut libvlc_media_player_t,
            play: Option<libvlc_audio_play_cb>,
            pause: Option<libvlc_audio_pause_cb>,
            resume: Option<libvlc_audio_resume_cb>,
            flush: Option<libvlc_audio_flush_cb>,
            drain: Option<libvlc_audio_drain_cb>,
            opaque: *mut c_void,
        ),
    >,
    pub audio_set_format: Option<
        unsafe extern "C" fn(
            mp: *mut libvlc_media_player_t,
            format: *const c_char,
            rate: c_uint,
            channels: c_uint,
        ),
    >,

    pub video_get_spu_description: Option<
        unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t) -> *mut LibVlcTrackDescription,
    >,
    pub video_get_spu:
        Option<unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t) -> c_int>,
    pub video_set_spu:
        Option<unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t, i_spu: c_int) -> c_int>,
    pub video_get_spu_delay:
        Option<unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t) -> i64>,
    pub video_set_spu_delay:
        Option<unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t, i_delay: i64) -> c_int>,
    pub track_description_list_release:
        Option<unsafe extern "C" fn(p_track_description: *mut LibVlcTrackDescription)>,
    pub player_add_slave: Option<
        unsafe extern "C" fn(
            p_mi: *mut libvlc_media_player_t,
            i_type: c_uint,
            psz_uri: *const c_char,
            b_select: bool,
        ) -> c_int,
    >,
    pub player_get_full_chapter_descriptions: Option<
        unsafe extern "C" fn(
            p_mi: *mut libvlc_media_player_t,
            i_chapters_of_title: c_int,
            pp_chapters: *mut *mut *mut LibVlcChapterDescription,
        ) -> c_int,
    >,
    pub chapter_descriptions_release: Option<
        unsafe extern "C" fn(p_chapters: *mut *mut LibVlcChapterDescription, i_count: c_uint),
    >,

    pub video_set_mouse_input: unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t, on: c_uint),
    pub video_set_key_input: unsafe extern "C" fn(p_mi: *mut libvlc_media_player_t, on: c_uint),
    pub video_get_size: unsafe extern "C" fn(
        p_mi: *mut libvlc_media_player_t,
        num: c_uint,
        px: *mut c_uint,
        py: *mut c_uint,
    ) -> c_int,
    pub video_set_callbacks: unsafe extern "C" fn(
        mp: *mut libvlc_media_player_t,
        lock: Option<libvlc_video_lock_cb>,
        unlock: Option<libvlc_video_unlock_cb>,
        display: Option<libvlc_video_display_cb>,
        opaque: *mut c_void,
    ),
    pub video_set_format: unsafe extern "C" fn(
        mp: *mut libvlc_media_player_t,
        chroma: *const c_char,
        width: c_uint,
        height: c_uint,
        pitch: c_uint,
    ),
    pub video_set_format_callbacks: unsafe extern "C" fn(
        mp: *mut libvlc_media_player_t,
        setup: Option<libvlc_video_format_cb>,
        cleanup: Option<libvlc_video_cleanup_cb>,
    ),
}

// SAFETY: `VlcApi` holds immutable function pointers resolved once from `libvlc.dll`, which remains loaded for process lifetime.
unsafe impl Send for VlcApi {}
unsafe impl Sync for VlcApi {}

static GLOBAL_VLC_API: OnceLock<Result<VlcApi, String>> = OnceLock::new();

impl VlcApi {
    pub fn global(vlc_dir: &Path) -> Result<&'static VlcApi, String> {
        GLOBAL_VLC_API
            .get_or_init(|| Self::load_from_dir(vlc_dir))
            .as_ref()
            .map_err(Clone::clone)
    }

    #[cfg(windows)]
    fn load_from_dir(vlc_dir: &Path) -> Result<Self, String> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::HMODULE;
        use windows_sys::Win32::System::LibraryLoader::{
            GetProcAddress, LoadLibraryExW, SetDllDirectoryW, LOAD_WITH_ALTERED_SEARCH_PATH,
        };

        if !vlc_dir.is_dir() {
            return Err(format!(
                "Không tìm thấy thư mục runtime libVLC tại: {}",
                sanitize_for_log(&vlc_dir.display().to_string())
            ));
        }

        let core_dll = vlc_dir.join("libvlccore.dll");
        let vlc_dll = vlc_dir.join("libvlc.dll");
        let plugins_dir = vlc_dir.join("plugins");

        if !verify_contained_file(&core_dll, vlc_dir) || !verify_contained_file(&vlc_dll, vlc_dir) {
            return Err(
                "Thư viện runtime libvlc.dll hoặc libvlccore.dll không tồn tại hoặc không vượt qua kiểm tra an toàn."
                    .to_string(),
            );
        }

        std::env::set_var("VLC_VERBOSE", "-1");
        if plugins_dir.is_dir() {
            std::env::set_var("VLC_PLUGIN_PATH", &plugins_dir);
        }

        let vlc_dir_w: Vec<u16> = vlc_dir
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let core_w: Vec<u16> = core_dll
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let vlc_w: Vec<u16> = vlc_dll
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        // SAFETY: Both DLL paths are verified regular files strictly contained in `vlc_dir`.
        // `LOAD_WITH_ALTERED_SEARCH_PATH` forces Windows loader to resolve dependent DLLs from `vlc_dir` first,
        // preventing Current-Working-Directory DLL hijacking.
        unsafe {
            let _ = SetDllDirectoryW(vlc_dir_w.as_ptr());
            let h_core = LoadLibraryExW(
                core_w.as_ptr(),
                std::ptr::null_mut(),
                LOAD_WITH_ALTERED_SEARCH_PATH,
            );
            if h_core.is_null() {
                return Err("Không thể nạp libvlccore.dll.".to_string());
            }

            let h_vlc = LoadLibraryExW(
                vlc_w.as_ptr(),
                std::ptr::null_mut(),
                LOAD_WITH_ALTERED_SEARCH_PATH,
            );
            if h_vlc.is_null() {
                return Err("Không thể nạp libvlc.dll.".to_string());
            }

            unsafe fn req_sym<T: Copy>(h: HMODULE, name: &[u8]) -> Result<T, String> {
                let proc = GetProcAddress(h, name.as_ptr());
                match proc {
                    Some(f) => Ok(std::mem::transmute_copy(&f)),
                    None => {
                        let s = String::from_utf8_lossy(&name[..name.len().saturating_sub(1)]);
                        Err(format!("Thiếu biểu tượng bắt buộc trong libvlc.dll: {s}"))
                    }
                }
            }

            unsafe fn opt_sym<T: Copy>(h: HMODULE, name: &[u8]) -> Option<T> {
                GetProcAddress(h, name.as_ptr()).map(|f| std::mem::transmute_copy(&f))
            }

            Ok(Self {
                new_instance: req_sym(h_vlc, b"libvlc_new\0")?,
                release_instance: req_sym(h_vlc, b"libvlc_release\0")?,
                media_new_path: req_sym(h_vlc, b"libvlc_media_new_path\0")?,
                media_release: req_sym(h_vlc, b"libvlc_media_release\0")?,
                media_add_option: opt_sym(h_vlc, b"libvlc_media_add_option\0"),
                media_get_duration: req_sym(h_vlc, b"libvlc_media_get_duration\0")?,
                media_parse_with_options: opt_sym(h_vlc, b"libvlc_media_parse_with_options\0"),
                media_get_parsed_status: opt_sym(h_vlc, b"libvlc_media_get_parsed_status\0"),
                media_tracks_get: opt_sym(h_vlc, b"libvlc_media_tracks_get\0"),
                media_tracks_release: opt_sym(h_vlc, b"libvlc_media_tracks_release\0"),

                player_new: req_sym(h_vlc, b"libvlc_media_player_new\0")?,
                player_release: req_sym(h_vlc, b"libvlc_media_player_release\0")?,
                player_set_media: req_sym(h_vlc, b"libvlc_media_player_set_media\0")?,
                player_set_hwnd: req_sym(h_vlc, b"libvlc_media_player_set_hwnd\0")?,
                player_play: req_sym(h_vlc, b"libvlc_media_player_play\0")?,
                player_set_pause: req_sym(h_vlc, b"libvlc_media_player_set_pause\0")?,
                player_pause: req_sym(h_vlc, b"libvlc_media_player_pause\0")?,
                player_stop: req_sym(h_vlc, b"libvlc_media_player_stop\0")?,
                player_is_playing: req_sym(h_vlc, b"libvlc_media_player_is_playing\0")?,
                player_get_state: req_sym(h_vlc, b"libvlc_media_player_get_state\0")?,
                player_get_time: req_sym(h_vlc, b"libvlc_media_player_get_time\0")?,
                player_set_time: req_sym(h_vlc, b"libvlc_media_player_set_time\0")?,
                player_get_length: req_sym(h_vlc, b"libvlc_media_player_get_length\0")?,
                player_set_position: req_sym(h_vlc, b"libvlc_media_player_set_position\0")?,
                player_get_rate: req_sym(h_vlc, b"libvlc_media_player_get_rate\0")?,
                player_set_rate: req_sym(h_vlc, b"libvlc_media_player_set_rate\0")?,

                audio_set_volume: req_sym(h_vlc, b"libvlc_audio_set_volume\0")?,
                audio_set_mute: req_sym(h_vlc, b"libvlc_audio_set_mute\0")?,
                audio_get_track_description: opt_sym(h_vlc, b"libvlc_audio_get_track_description\0"),
                audio_get_track: opt_sym(h_vlc, b"libvlc_audio_get_track\0"),
                audio_set_track: opt_sym(h_vlc, b"libvlc_audio_set_track\0"),
                audio_set_callbacks: opt_sym(h_vlc, b"libvlc_audio_set_callbacks\0"),
                audio_set_format: opt_sym(h_vlc, b"libvlc_audio_set_format\0"),
                video_get_spu_description: opt_sym(h_vlc, b"libvlc_video_get_spu_description\0"),
                video_get_spu: opt_sym(h_vlc, b"libvlc_video_get_spu\0"),
                video_set_spu: opt_sym(h_vlc, b"libvlc_video_set_spu\0"),
                video_get_spu_delay: opt_sym(h_vlc, b"libvlc_video_get_spu_delay\0"),
                video_set_spu_delay: opt_sym(h_vlc, b"libvlc_video_set_spu_delay\0"),
                track_description_list_release: opt_sym(
                    h_vlc,
                    b"libvlc_track_description_list_release\0",
                ),
                player_add_slave: opt_sym(h_vlc, b"libvlc_media_player_add_slave\0"),
                player_get_full_chapter_descriptions: opt_sym(
                    h_vlc,
                    b"libvlc_media_player_get_full_chapter_descriptions\0",
                ),
                chapter_descriptions_release: opt_sym(
                    h_vlc,
                    b"libvlc_chapter_descriptions_release\0",
                ),

                video_set_mouse_input: req_sym(h_vlc, b"libvlc_video_set_mouse_input\0")?,
                video_set_key_input: req_sym(h_vlc, b"libvlc_video_set_key_input\0")?,
                video_get_size: req_sym(h_vlc, b"libvlc_video_get_size\0")?,
                video_set_callbacks: req_sym(h_vlc, b"libvlc_video_set_callbacks\0")?,
                video_set_format: req_sym(h_vlc, b"libvlc_video_set_format\0")?,
                video_set_format_callbacks: req_sym(h_vlc, b"libvlc_video_set_format_callbacks\0")?,
            })
        }
    }

    #[cfg(not(windows))]
    fn load_from_dir(_vlc_dir: &Path) -> Result<Self, String> {
        Err("libVLC dynamic loader is configured for Windows x64.".to_string())
    }
}
