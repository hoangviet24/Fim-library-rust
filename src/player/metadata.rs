use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::fs;
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, Local};

use crate::player::vlc_ffi::{LibVlcAudioTrack, LibVlcMediaTrack, LibVlcVideoTrack, VlcApi};
use crate::security::{
    check_disguised_or_invalid_media, find_safe_ffprobe, get_safe_vlc_args, run_ffprobe_safely,
    sanitize_metadata_text, validate_path, verify_contained_file,
};
use crate::utils::{
    format_bitrate, format_duration_opt, format_file_size, format_file_size_short,
    format_with_commas, gcd_u32, normalize_path_key,
};

#[derive(Debug, Clone)]
pub struct GeneralMetadata {
    pub file_name: String,
    pub file_type: String,
    pub file_location: String,
    pub full_path: String,
    pub file_size: String,
    pub file_size_short: String,
    pub created_date: String,
    pub modified_date: String,
    pub accessed_date: String,
}

#[derive(Debug, Clone)]
pub struct VideoStreamInfo {
    pub resolution: String,
    pub width: u32,
    pub height: u32,
    pub video_quality: String,
    pub frame_rate: String,
    pub video_codec: String,
    pub bitrate: String,
    pub duration: String,
    pub aspect_ratio: String,
    pub pixel_format: String,
}

impl Default for VideoStreamInfo {
    fn default() -> Self {
        Self {
            resolution: "Unavailable".into(),
            width: 0,
            height: 0,
            video_quality: "Unavailable".into(),
            frame_rate: "Unavailable".into(),
            video_codec: "Unavailable".into(),
            bitrate: "Unavailable".into(),
            duration: "Unavailable".into(),
            aspect_ratio: "Unavailable".into(),
            pixel_format: "Unavailable".into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AudioStreamInfo {
    pub stream_index: usize,
    pub codec: String,
    pub bitrate: String,
    pub sample_rate: String,
    pub channels: String,
    pub language: String,
    pub title: String,
}

#[derive(Debug, Clone)]
pub struct SubtitleStreamInfo {
    pub stream_index: usize,
    pub codec: String,
    pub language: String,
    pub title: String,
    pub source: String,
}

#[derive(Debug, Clone)]
pub struct VideoMetadataResult {
    pub exists: bool,
    pub error: Option<String>,
    pub engine: String,
    pub general: GeneralMetadata,
    pub video: VideoStreamInfo,
    pub audio_streams: Vec<AudioStreamInfo>,
    pub subtitle_streams: Vec<SubtitleStreamInfo>,
}

type CacheKey = String;
type CacheEntry = (Option<SystemTime>, u64, VideoMetadataResult);

static METADATA_CACHE: LazyLock<Mutex<HashMap<CacheKey, CacheEntry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn invalidate_metadata_cache(file_path: Option<&Path>) {
    if let Ok(mut cache) = METADATA_CACHE.lock() {
        match file_path {
            Some(p) => {
                cache.remove(&normalize_path_key(p));
            }
            None => cache.clear(),
        }
    }
}

fn format_systime(st: Option<SystemTime>) -> String {
    match st {
        Some(t) => {
            let dt: DateTime<Local> = t.into();
            dt.format("%Y-%m-%d %H:%M:%S").to_string()
        }
        None => "Unavailable".to_string(),
    }
}

fn video_type_label(ext_lower: &str) -> String {
    match ext_lower {
        ".mp4" => "MP4 Video (.mp4)".into(),
        ".mkv" => "Matroska Video (.mkv)".into(),
        ".avi" => "AVI Video (.avi)".into(),
        ".mov" => "QuickTime Movie (.mov)".into(),
        ".flv" => "Flash Video (.flv)".into(),
        ".wmv" => "Windows Media Video (.wmv)".into(),
        ".webm" => "WebM Video (.webm)".into(),
        ".m4v" => "MPEG-4 Video (.m4v)".into(),
        ".ts" => "MPEG Transport Stream (.ts)".into(),
        other if !other.is_empty() => {
            format!("{} Video ({other})", other.trim_start_matches('.').to_uppercase())
        }
        _ => "Video File".into(),
    }
}

fn map_video_codec(code: &str) -> String {
    match code {
        "h264" | "avc1" | "avc" => "H.264 / AVC".into(),
        "hevc" | "h265" | "hev1" | "hvc1" => "H.265 / HEVC".into(),
        "av1" | "av01" => "AV1 (AOMedia Video 1)".into(),
        "vp9" => "Google VP9".into(),
        "vp8" => "Google VP8".into(),
        "mpeg4" | "mp4v" => "MPEG-4 Part 2".into(),
        "mpeg2video" => "MPEG-2 Video".into(),
        "mpeg1video" => "MPEG-1 Video".into(),
        "wmv3" => "Windows Media Video 9".into(),
        "vc1" => "VC-1".into(),
        "prores" => "Apple ProRes".into(),
        "mjpeg" => "Motion JPEG".into(),
        "" => "Unavailable".into(),
        other => other.to_uppercase(),
    }
}

fn map_audio_codec(code: &str) -> String {
    match code {
        "aac" | "mp4a" => "AAC (Advanced Audio Coding)".into(),
        "mp3" | "mpga" => "MP3 (MPEG Audio Layer III)".into(),
        "ac3" | "a52" => "AC-3 (Dolby Digital)".into(),
        "eac3" => "E-AC-3 (Dolby Digital Plus)".into(),
        "dts" => "DTS Coherent Acoustics".into(),
        "flac" => "FLAC (Free Lossless Audio Codec)".into(),
        "opus" => "Opus Audio".into(),
        "vorbis" => "Vorbis Audio".into(),
        "pcm_s16le" => "PCM 16-bit Little Endian".into(),
        "pcm_s24le" => "PCM 24-bit Little Endian".into(),
        "wmav2" => "Windows Media Audio 2".into(),
        "alac" => "Apple Lossless (ALAC)".into(),
        "" => "Unavailable".into(),
        other => other.to_uppercase(),
    }
}

fn map_subtitle_codec(code: &str) -> String {
    match code {
        "subrip" | "srt" => "SubRip (SRT)".into(),
        "subt" => "SubRip / Text Subtitle".into(),
        "ass" => "Advanced SubStation Alpha (ASS)".into(),
        "ssa" => "SubStation Alpha (SSA)".into(),
        "mov_text" | "tx3g" => "MPEG-4 Timed Text (TX3G)".into(),
        "webvtt" | "vtt" => "WebVTT".into(),
        "hdmv_pgs_subtitle" | "pgs" => "Blu-ray Presentation Graphic Stream (PGS)".into(),
        "dvd_subtitle" | "spu" => "DVD VobSub".into(),
        "dvb_subtitle" => "DVB Subtitle".into(),
        "" => "Subtitle".into(),
        other => other.to_uppercase(),
    }
}

fn format_language(code: &str) -> String {
    let lower = code.trim().to_ascii_lowercase();
    if lower.is_empty() || matches!(lower.as_str(), "und" | "unk" | "unknown" | "n/a") {
        return "Unknown".into();
    }
    match lower.as_str() {
        "vi" | "vie" => "Vietnamese (Tiếng Việt)".into(),
        "en" | "eng" => "English (Tiếng Anh)".into(),
        "ja" | "jpn" => "Japanese (Tiếng Nhật)".into(),
        "ko" | "kor" => "Korean (Tiếng Hàn)".into(),
        "zh" | "chi" | "zho" => "Chinese (Tiếng Trung)".into(),
        "fr" | "fre" | "fra" => "French (Tiếng Pháp)".into(),
        "de" | "ger" | "deu" => "German (Tiếng Đức)".into(),
        "es" | "spa" => "Spanish (Tiếng Tây Ban Nha)".into(),
        "ru" | "rus" => "Russian (Tiếng Nga)".into(),
        "th" | "tha" => "Thai (Tiếng Thái)".into(),
        "id" | "ind" => "Indonesian (Tiếng Indonesia)".into(),
        _ => code.to_string(),
    }
}

pub fn classify_video_quality(width: u32, height: u32) -> String {
    if width == 0 || height == 0 {
        return "Unavailable".into();
    }
    let short_side = width.min(height);
    let long_side = width.max(height);
    if long_side >= 7600 || short_side >= 4300 {
        "4320p (8K UHD)".into()
    } else if long_side >= 3800 || short_side >= 2100 {
        "2160p (4K UHD)".into()
    } else if long_side >= 2500 || short_side >= 1400 {
        "1440p (2K QHD)".into()
    } else if long_side >= 1900 || short_side >= 1000 {
        "1080p (Full HD)".into()
    } else if long_side >= 1200 || short_side >= 700 {
        "720p (HD)".into()
    } else if long_side >= 800 || short_side >= 460 {
        "480p (SD)".into()
    } else if short_side >= 350 {
        "360p".into()
    } else {
        format!("{short_side}p")
    }
}

fn calculate_aspect_ratio(width: u32, height: u32, dar: Option<&str>) -> String {
    if let Some(d) = dar {
        if d.contains(':') && !matches!(d, "0:1" | "N/A" | "0:0") {
            return d.to_string();
        }
    }
    if width == 0 || height == 0 {
        return "Unavailable".into();
    }
    let ratio = (width as f64) / (height as f64);
    let common = [
        (16.0 / 9.0, "16:9"),
        (4.0 / 3.0, "4:3"),
        (21.0 / 9.0, "21:9"),
        (64.0 / 27.0, "21:9 (64:27)"),
        (43.0 / 18.0, "21:9 (43:18)"),
        (18.0 / 9.0, "18:9 (2:1)"),
        (1.0, "1:1"),
        (9.0 / 16.0, "9:16 (Vertical)"),
        (2.39, "2.39:1 (Anamorphic)"),
        (2.35, "2.35:1 (CinemaScope)"),
        (1.85, "1.85:1 (Widescreen)"),
    ];
    for (target, label) in common {
        if (ratio - target).abs() < 0.03 {
            return label.to_string();
        }
    }
    let g = gcd_u32(width, height);
    format!("{}:{}", width / g, height / g)
}

fn format_channels(channels: u32, layout: Option<&str>) -> String {
    if channels == 0 {
        return "Unavailable".into();
    }
    if let Some(lay) = layout.filter(|s| !s.trim().is_empty()) {
        let low = lay.trim().to_ascii_lowercase();
        if low == "mono" {
            return "1 channel (Mono)".into();
        } else if low == "stereo" {
            return "2 channels (Stereo)".into();
        } else if low.contains("5.1") {
            return format!("{channels} channels (5.1 Surround)");
        } else if low.contains("7.1") {
            return format!("{channels} channels (7.1 Surround)");
        }
        return format!("{channels} channels ({lay})");
    }
    match channels {
        1 => "1 channel (Mono)".into(),
        2 => "2 channels (Stereo)".into(),
        3 => "3 channels (2.1)".into(),
        6 => "6 channels (5.1 Surround)".into(),
        8 => "8 channels (7.1 Surround)".into(),
        n => format!("{n} channels"),
    }
}

fn format_fps(fps: Option<f64>) -> String {
    match fps {
        Some(v) if v.is_finite() && v > 0.0 => {
            if (v - v.round()).abs() < 0.01 {
                format!("{} FPS", v.round() as u32)
            } else {
                format!("{v:.3} FPS")
            }
        }
        _ => "Unavailable".into(),
    }
}

fn fourcc_to_str(fourcc: u32) -> String {
    if fourcc == 0 {
        return String::new();
    }
    let bytes = fourcc.to_le_bytes();
    bytes
        .iter()
        .filter(|&&b| b.is_ascii_graphic() || b == b' ')
        .map(|&b| (b as char).to_ascii_lowercase())
        .collect::<String>()
        .trim()
        .to_string()
}

fn extract_via_ffprobe(
    file_path: &Path,
    ffprobe_bin: &Path,
) -> Option<(VideoStreamInfo, Vec<AudioStreamInfo>, Vec<SubtitleStreamInfo>)> {
    let data = run_ffprobe_safely(file_path, ffprobe_bin, Duration::from_secs(6), 2 * 1024 * 1024)?;
    let streams = data.get("streams")?.as_array()?;
    let fmt = data.get("format");

    let fmt_duration = fmt
        .and_then(|f| f.get("duration"))
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok());
    let fmt_bitrate = fmt
        .and_then(|f| f.get("bit_rate"))
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<u64>().ok());

    let mut video_info: Option<VideoStreamInfo> = None;
    let mut audio_streams = Vec::new();
    let mut subtitle_streams = Vec::new();

    for s in streams {
        let codec_type = s.get("codec_type").and_then(|v| v.as_str()).unwrap_or("");
        let tags = s.get("tags").and_then(|v| v.as_object());
        let disposition = s.get("disposition").and_then(|v| v.as_object());

        if codec_type == "video" && video_info.is_none() {
            if disposition
                .and_then(|d| d.get("attached_pic"))
                .and_then(|v| v.as_i64())
                == Some(1)
            {
                continue;
            }
            let width = s.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let height = s.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let codec_raw = sanitize_metadata_text(
                s.get("codec_name").and_then(|v| v.as_str()).unwrap_or(""),
                60,
                "",
            )
            .to_ascii_lowercase();
            let profile = sanitize_metadata_text(
                s.get("profile").and_then(|v| v.as_str()).unwrap_or(""),
                60,
                "",
            );
            let mut codec_disp = map_video_codec(&codec_raw);
            if !profile.is_empty()
                && !matches!(profile.to_ascii_lowercase().as_str(), "unknown" | "unavailable")
                && !codec_raw.is_empty()
            {
                codec_disp = sanitize_metadata_text(&format!("{codec_disp} ({profile})"), 120, "Unavailable");
            }

            let mut fps_val = None;
            for key in ["avg_frame_rate", "r_frame_rate"] {
                if let Some(fr_str) = s.get(key).and_then(|v| v.as_str()) {
                    if let Some((n_s, d_s)) = fr_str.split_once('/') {
                        if let (Ok(n), Ok(d)) = (n_s.parse::<f64>(), d_s.parse::<f64>()) {
                            if n > 0.0 && d > 0.0 {
                                fps_val = Some(n / d);
                                break;
                            }
                        }
                    }
                }
            }

            let v_bitrate = s
                .get("bit_rate")
                .and_then(|v| v.as_str())
                .and_then(|b| b.parse::<u64>().ok())
                .or_else(|| {
                    tags.and_then(|t| t.get("BPS").or_else(|| t.get("BPS-eng")))
                        .and_then(|v| v.as_str())
                        .and_then(|b| b.parse::<u64>().ok())
                })
                .or(fmt_bitrate);

            let dur_val = s
                .get("duration")
                .and_then(|v| v.as_str())
                .and_then(|d| d.parse::<f64>().ok())
                .or(fmt_duration);

            let dar = s
                .get("display_aspect_ratio")
                .and_then(|v| v.as_str())
                .map(|d| sanitize_metadata_text(d, 40, ""));
            let pix_fmt = sanitize_metadata_text(
                s.get("pix_fmt").and_then(|v| v.as_str()).unwrap_or(""),
                60,
                "Unavailable",
            );

            video_info = Some(VideoStreamInfo {
                resolution: if width > 0 && height > 0 {
                    format!("{width} × {height}")
                } else {
                    "Unavailable".into()
                },
                width,
                height,
                video_quality: classify_video_quality(width, height),
                frame_rate: format_fps(fps_val),
                video_codec: codec_disp,
                bitrate: format_bitrate(v_bitrate),
                duration: format_duration_opt(dur_val),
                aspect_ratio: calculate_aspect_ratio(width, height, dar.as_deref()),
                pixel_format: pix_fmt,
            });
        } else if codec_type == "audio" {
            let codec_raw = sanitize_metadata_text(
                s.get("codec_name").and_then(|v| v.as_str()).unwrap_or(""),
                60,
                "",
            )
            .to_ascii_lowercase();
            let a_bitrate = s
                .get("bit_rate")
                .and_then(|v| v.as_str())
                .and_then(|b| b.parse::<u64>().ok())
                .or_else(|| {
                    tags.and_then(|t| t.get("BPS").or_else(|| t.get("BPS-eng")))
                        .and_then(|v| v.as_str())
                        .and_then(|b| b.parse::<u64>().ok())
                });
            let sample_rate = s
                .get("sample_rate")
                .and_then(|v| v.as_str())
                .and_then(|sr| sr.parse::<u64>().ok())
                .map(|sr| format!("{} Hz ({:.1} kHz)", format_with_commas(sr), sr as f64 / 1000.0))
                .unwrap_or_else(|| "Unavailable".into());

            let channels = s.get("channels").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let layout = s.get("channel_layout").and_then(|v| v.as_str());
            let lang_raw = tags
                .and_then(|t| t.get("language").or_else(|| t.get("LANGUAGE")))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let title_raw = sanitize_metadata_text(
                tags.and_then(|t| t.get("title").or_else(|| t.get("TITLE")))
                    .and_then(|v| v.as_str())
                    .unwrap_or(""),
                120,
                "",
            );
            let is_default = disposition
                .and_then(|d| d.get("default"))
                .and_then(|v| v.as_i64())
                == Some(1);

            audio_streams.push(AudioStreamInfo {
                stream_index: audio_streams.len() + 1,
                codec: map_audio_codec(&codec_raw),
                bitrate: format_bitrate(a_bitrate),
                sample_rate,
                channels: format_channels(channels, layout),
                language: format_language(lang_raw),
                title: if !title_raw.is_empty() {
                    title_raw
                } else if is_default {
                    "Default Audio Track".into()
                } else {
                    "Audio Stream".into()
                },
            });
        } else if codec_type == "subtitle" {
            let codec_raw = sanitize_metadata_text(
                s.get("codec_name").and_then(|v| v.as_str()).unwrap_or(""),
                60,
                "",
            )
            .to_ascii_lowercase();
            let lang_raw = tags
                .and_then(|t| t.get("language").or_else(|| t.get("LANGUAGE")))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let title_raw = sanitize_metadata_text(
                tags.and_then(|t| t.get("title").or_else(|| t.get("TITLE")))
                    .and_then(|v| v.as_str())
                    .unwrap_or(""),
                120,
                "",
            );
            let mut flags = Vec::new();
            if disposition
                .and_then(|d| d.get("default"))
                .and_then(|v| v.as_i64())
                == Some(1)
            {
                flags.push("Default");
            }
            if disposition
                .and_then(|d| d.get("forced"))
                .and_then(|v| v.as_i64())
                == Some(1)
            {
                flags.push("Forced");
            }
            let flag_suffix = if flags.is_empty() {
                String::new()
            } else {
                format!(" ({})", flags.join(", "))
            };
            let idx = subtitle_streams.len() + 1;
            let title = if title_raw.is_empty() {
                format!("Embedded Track #{idx}{flag_suffix}")
            } else {
                format!("{title_raw}{flag_suffix}")
            };

            subtitle_streams.push(SubtitleStreamInfo {
                stream_index: idx,
                codec: map_subtitle_codec(&codec_raw),
                language: format_language(lang_raw),
                title,
                source: "Embedded".into(),
            });
        }
    }

    Some((video_info?, audio_streams, subtitle_streams))
}

fn extract_via_libvlc(
    file_path: &Path,
    vlc_dir: &Path,
    file_size: u64,
) -> (VideoStreamInfo, Vec<AudioStreamInfo>, Vec<SubtitleStreamInfo>) {
    let mut width = 0u32;
    let mut height = 0u32;
    let mut fps_val: Option<f64> = None;
    let mut duration_sec: Option<f64> = None;
    let mut v_codec = String::new();
    let mut v_bitrate: Option<u64> = None;
    let mut dar_str: Option<String> = None;
    let mut audio_streams = Vec::new();
    let mut subtitle_streams = Vec::new();

    if let Ok(api) = VlcApi::global(vlc_dir) {
        let c_args: Vec<CString> = get_safe_vlc_args()
            .into_iter()
            .filter_map(|s| CString::new(s).ok())
            .collect();
        let c_ptrs: Vec<*const i8> = c_args.iter().map(|s| s.as_ptr()).collect();

        if let Ok(c_path) = CString::new(file_path.to_string_lossy().as_bytes()) {
            // SAFETY: Creates isolated short-lived `libvlc_instance_t` and `libvlc_media_t` to parse local headers,
            // releasing tracks, media, and instance before returning.
            unsafe {
                let inst = (api.new_instance)(c_ptrs.len() as i32, c_ptrs.as_ptr());
                if !inst.is_null() {
                    let media = (api.media_new_path)(inst, c_path.as_ptr());
                    if !media.is_null() {
                        if let (Some(parse_fn), Some(status_fn)) =
                            (api.media_parse_with_options, api.media_get_parsed_status)
                        {
                            // 0x00 == libvlc_media_parse_local
                            let _ = parse_fn(media, 0, 3000);
                            let start = Instant::now();
                            while start.elapsed() < Duration::from_millis(1500) {
                                let st = status_fn(media);
                                // 1=skipped, 2=failed, 3=timeout, 4=done
                                if matches!(st, 1..=4) {
                                    break;
                                }
                                std::thread::sleep(Duration::from_millis(40));
                            }
                        }

                        let dur_ms = (api.media_get_duration)(media);
                        if dur_ms > 0 {
                            duration_sec = Some(dur_ms as f64 / 1000.0);
                        }

                        if let (Some(tracks_get), Some(tracks_rel)) =
                            (api.media_tracks_get, api.media_tracks_release)
                        {
                            let mut tracks_ptr: *mut *mut LibVlcMediaTrack = std::ptr::null_mut();
                            let count = tracks_get(media, &mut tracks_ptr);
                            if count > 0 && !tracks_ptr.is_null() {
                                for i in 0..(count as usize) {
                                    let t_ptr = *tracks_ptr.add(i);
                                    if t_ptr.is_null() {
                                        continue;
                                    }
                                    let t: &LibVlcMediaTrack = &*t_ptr;
                                    let fcc = if t.i_original_fourcc != 0 {
                                        t.i_original_fourcc
                                    } else {
                                        t.i_codec
                                    };
                                    let codec_code = fourcc_to_str(fcc);
                                    let lang = if !t.psz_language.is_null() {
                                        sanitize_metadata_text(
                                            &CStr::from_ptr(t.psz_language).to_string_lossy(),
                                            32,
                                            "",
                                        )
                                    } else {
                                        String::new()
                                    };
                                    let desc = if !t.psz_description.is_null() {
                                        sanitize_metadata_text(
                                            &CStr::from_ptr(t.psz_description).to_string_lossy(),
                                            120,
                                            "",
                                        )
                                    } else {
                                        String::new()
                                    };
                                    let br = (t.i_bitrate > 0).then_some(t.i_bitrate as u64);

                                    if t.i_type == 1 && width == 0 && !t.u_ptr.is_null() {
                                        let vt = &*(t.u_ptr as *const LibVlcVideoTrack);
                                        width = vt.i_width;
                                        height = vt.i_height;
                                        if vt.i_frame_rate_num > 0 && vt.i_frame_rate_den > 0 {
                                            fps_val = Some(
                                                vt.i_frame_rate_num as f64
                                                    / vt.i_frame_rate_den as f64,
                                            );
                                        }
                                        if vt.i_sar_num > 0
                                            && vt.i_sar_den > 0
                                            && vt.i_sar_num != vt.i_sar_den
                                            && width > 0
                                            && height > 0
                                        {
                                            let dw = width.saturating_mul(vt.i_sar_num);
                                            let dh = height.saturating_mul(vt.i_sar_den);
                                            let g = gcd_u32(dw, dh);
                                            dar_str = Some(format!("{}:{}", dw / g, dh / g));
                                        }
                                        v_codec = codec_code;
                                        v_bitrate = br;
                                    } else if t.i_type == 0 {
                                        let (ch, sr) = if !t.u_ptr.is_null() {
                                            let at = &*(t.u_ptr as *const LibVlcAudioTrack);
                                            (at.i_channels, at.i_rate)
                                        } else {
                                            (0, 0)
                                        };
                                        let sr_disp = if sr > 0 {
                                            format!(
                                                "{} Hz ({:.1} kHz)",
                                                format_with_commas(sr as u64),
                                                sr as f64 / 1000.0
                                            )
                                        } else {
                                            "Unavailable".into()
                                        };
                                        let idx = audio_streams.len() + 1;
                                        audio_streams.push(AudioStreamInfo {
                                            stream_index: idx,
                                            codec: map_audio_codec(&codec_code),
                                            bitrate: format_bitrate(br),
                                            sample_rate: sr_disp,
                                            channels: format_channels(ch, None),
                                            language: format_language(&lang),
                                            title: if desc.is_empty() {
                                                format!("Audio Track #{idx}")
                                            } else {
                                                desc
                                            },
                                        });
                                    } else if t.i_type == 2 {
                                        let idx = subtitle_streams.len() + 1;
                                        subtitle_streams.push(SubtitleStreamInfo {
                                            stream_index: idx,
                                            codec: map_subtitle_codec(&codec_code),
                                            language: format_language(&lang),
                                            title: if desc.is_empty() {
                                                format!("Embedded Track #{idx}")
                                            } else {
                                                desc
                                            },
                                            source: "Embedded".into(),
                                        });
                                    }
                                }
                                tracks_rel(tracks_ptr, count);
                            }
                        }
                        (api.media_release)(media);
                    }
                    (api.release_instance)(inst);
                }
            }
        }
    }

    if v_bitrate.is_none() {
        if let Some(dur) = duration_sec.filter(|&d| d > 0.0) {
            if file_size > 0 {
                v_bitrate = Some(((file_size as f64 * 8.0) / dur).round() as u64);
            }
        }
    }

    let video_info = VideoStreamInfo {
        resolution: if width > 0 && height > 0 {
            format!("{width} × {height}")
        } else {
            "Unavailable".into()
        },
        width,
        height,
        video_quality: classify_video_quality(width, height),
        frame_rate: format_fps(fps_val),
        video_codec: map_video_codec(&v_codec),
        bitrate: format_bitrate(v_bitrate),
        duration: format_duration_opt(duration_sec),
        aspect_ratio: calculate_aspect_ratio(width, height, dar_str.as_deref()),
        pixel_format: "Unavailable".into(),
    };

    (video_info, audio_streams, subtitle_streams)
}

fn detect_external_subtitles(video_path: &Path) -> Vec<SubtitleStreamInfo> {
    let mut subs = Vec::new();
    let Some(folder) = video_path.parent() else {
        return subs;
    };
    let Some(stem) = video_path.file_stem().and_then(|s| s.to_str()) else {
        return subs;
    };
    let base_lower = stem.to_lowercase();

    let Ok(rd) = fs::read_dir(folder) else {
        return subs;
    };

    let mut files: Vec<std::path::PathBuf> = rd.flatten().map(|e| e.path()).collect();
    files.sort_by_key(|p| normalize_path_key(p));

    for cand in files {
        if !verify_contained_file(&cand, folder) {
            continue;
        }
        let Some(fname) = cand.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(cand_stem) = cand.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let ext_lower = cand
            .extension()
            .and_then(|s| s.to_str())
            .map(|e| format!(".{}", e.to_ascii_lowercase()))
            .unwrap_or_default();

        let codec_label = match ext_lower.as_str() {
            ".srt" => "SubRip (SRT - External)",
            ".ass" => "Advanced SubStation Alpha (ASS - External)",
            ".ssa" => "SubStation Alpha (SSA - External)",
            ".vtt" => "WebVTT (External)",
            _ => continue,
        };

        if cand_stem.to_lowercase().starts_with(&base_lower) {
            let suffix_raw: String = cand_stem.chars().skip(stem.chars().count()).collect();
            let suffix = suffix_raw.trim_matches(|c| matches!(c, '.' | '_' | '-' | ' '));
            let lang = if suffix.is_empty() {
                "Unknown".into()
            } else {
                format_language(suffix)
            };
            subs.push(SubtitleStreamInfo {
                stream_index: 0,
                codec: codec_label.into(),
                language: lang,
                title: sanitize_metadata_text(fname, 140, "Subtitle"),
                source: "External File".into(),
            });
        }
    }
    subs
}

fn unavailable_result(raw_path: &Path, err_msg: String) -> VideoMetadataResult {
    let fname = raw_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Unavailable");
    let loc = raw_path
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "Unavailable".into());
    VideoMetadataResult {
        exists: false,
        error: Some(err_msg),
        engine: "Unavailable".into(),
        general: GeneralMetadata {
            file_name: sanitize_metadata_text(fname, 260, "Unavailable"),
            file_type: "Unavailable".into(),
            file_location: sanitize_metadata_text(&loc, 260, "Unavailable"),
            full_path: raw_path.to_string_lossy().to_string(),
            file_size: "Unavailable".into(),
            file_size_short: "Unavailable".into(),
            created_date: "Unavailable".into(),
            modified_date: "Unavailable".into(),
            accessed_date: "Unavailable".into(),
        },
        video: VideoStreamInfo::default(),
        audio_streams: Vec::new(),
        subtitle_streams: Vec::new(),
    }
}

/// Extract complete General, Video, Audio, and Subtitle metadata asynchronously-safe.
/// Uses hardened `ffprobe` when available on `PATH`, falling back seamlessly to embedded `libVLC` track parsing.
pub fn extract_video_metadata(file_path: &Path, vlc_dir: &Path) -> VideoMetadataResult {
    let abs_path = match validate_path(&file_path.to_string_lossy(), false) {
        Ok(p) => p,
        Err(e) => return unavailable_result(file_path, e.to_string()),
    };

    if !abs_path.is_file() {
        return unavailable_result(
            &abs_path,
            "Tệp video không tồn tại hoặc đã bị di chuyển / xóa khỏi ổ đĩa.".into(),
        );
    }

    if let Err(e) = check_disguised_or_invalid_media(&abs_path) {
        return unavailable_result(&abs_path, e.to_string());
    }

    let meta = match fs::metadata(&abs_path) {
        Ok(m) => m,
        Err(e) => return unavailable_result(&abs_path, format!("Không thể đọc thuộc tính tệp: {e}")),
    };

    let file_size = meta.len();
    let mtime = meta.modified().ok();
    let ctime = meta.created().ok();
    let atime = meta.accessed().ok();
    let norm_key = normalize_path_key(&abs_path);

    if let Ok(cache) = METADATA_CACHE.lock() {
        if let Some((cached_mtime, cached_size, cached_res)) = cache.get(&norm_key) {
            if *cached_mtime == mtime && *cached_size == file_size {
                return cached_res.clone();
            }
        }
    }

    let ext_lower = abs_path
        .extension()
        .and_then(|s| s.to_str())
        .map(|e| format!(".{}", e.to_ascii_lowercase()))
        .unwrap_or_default();

    let general = GeneralMetadata {
        file_name: sanitize_metadata_text(
            abs_path.file_name().and_then(|s| s.to_str()).unwrap_or(""),
            260,
            "Unavailable",
        ),
        file_type: video_type_label(&ext_lower),
        file_location: sanitize_metadata_text(
            &abs_path
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            260,
            "Unavailable",
        ),
        full_path: abs_path.to_string_lossy().to_string(),
        file_size: format_file_size(file_size),
        file_size_short: format_file_size_short(file_size),
        created_date: format_systime(ctime),
        modified_date: format_systime(mtime),
        accessed_date: format_systime(atime),
    };

    let (engine, video, audio_streams, mut subtitle_streams) =
        if let Some((v, a, s)) = find_safe_ffprobe().and_then(|bin| extract_via_ffprobe(&abs_path, &bin)) {
            ("FFprobe".to_string(), v, a, s)
        } else {
            let (v, a, s) = extract_via_libvlc(&abs_path, vlc_dir, file_size);
            ("LibVLC".to_string(), v, a, s)
        };

    for mut ext_sub in detect_external_subtitles(&abs_path) {
        ext_sub.stream_index = subtitle_streams.len() + 1;
        subtitle_streams.push(ext_sub);
    }

    let result = VideoMetadataResult {
        exists: true,
        error: None,
        engine,
        general,
        video,
        audio_streams,
        subtitle_streams,
    };

    if let Ok(mut cache) = METADATA_CACHE.lock() {
        cache.insert(norm_key, (mtime, file_size, result.clone()));
    }

    result
}
