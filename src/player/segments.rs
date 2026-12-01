use std::ffi::{c_char, c_int, CString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::player::engine::ChapterMarker;
use crate::player::vlc_ffi::VlcApi;

/// Detected Opening and Ending timestamps (milliseconds) for an episode.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EpisodeSegments {
    pub op_start_ms: Option<i64>,
    pub op_end_ms: Option<i64>,
    pub ed_start_ms: Option<i64>,
    pub ed_end_ms: Option<i64>,
}

/// Active non-intrusive floating prompt for the current playback position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SegmentPrompt {
    None,
    /// Inside exact detected Opening — clicking seeks cleanly to `target_ms`.
    /// Purely time-range driven: rewinds back into OP naturally show the button again!
    SkipOpening { target_ms: i64 },
    /// Inside exact detected Ending, and a Post-Credits / Preview scene (`>= 15s`) follows `target_ms`!
    /// Primary action skips to `target_ms` (preserving post-credits); secondary jumps to Next Episode.
    SkipEndingWithPostCredits { target_ms: i64, has_next: bool },
    /// Inside exact detected Ending with no post-credits scene remaining (`< 15s` left after ED).
    NextEpisodeAtEnding,
    /// Within the final 25 seconds of an episode when a next episode exists.
    NextEpisodeNearEnd,
}

impl EpisodeSegments {
    pub fn has_any(&self) -> bool {
        (self.op_start_ms.is_some() && self.op_end_ms.is_some())
            || (self.ed_start_ms.is_some() && self.ed_end_ms.is_some())
    }

    pub fn from_tuple(t: (Option<i64>, Option<i64>, Option<i64>, Option<i64>)) -> Self {
        Self {
            op_start_ms: t.0,
            op_end_ms: t.1,
            ed_start_ms: t.2,
            ed_end_ms: t.3,
        }
    }

    /// Determine which floating action prompt (if any) should be shown at `current_ms`.
    /// Strictly driven by genuinely detected OP/ED timestamps (Chapters or Cross-Episode Audio Fingerprint):
    /// - Never guesses blindly at the start of an episode.
    /// - Rewinding back into a detected Opening/Ending naturally shows the skip button again.
    /// - Preserves Post-Credits / Preview scenes when `total_ms - ed_end_ms >= 15_000`.
    pub fn active_prompt(
        &self,
        current_ms: i64,
        total_ms: i64,
        has_next_episode: bool,
    ) -> SegmentPrompt {
        if total_ms <= 0 || current_ms < 0 {
            return SegmentPrompt::None;
        }

        // 1. Inside exact detected Opening (handles 0:00, 1:30, 6:00+ cold opens, AND rewinds!)
        if let (Some(op_s), Some(op_e)) = (self.op_start_ms, self.op_end_ms) {
            if op_e > op_s + 10_000 && current_ms >= op_s && current_ms < op_e - 1_500 {
                return SegmentPrompt::SkipOpening { target_ms: op_e };
            }
        }

        // 2. Inside exact detected Ending (preserves Post-Credits scenes!)
        if let (Some(ed_s), Some(ed_e)) = (self.ed_start_ms, self.ed_end_ms) {
            if ed_e > ed_s + 10_000 && current_ms >= ed_s && current_ms < ed_e - 1_500 {
                let remaining_after_ed = total_ms.saturating_sub(ed_e);
                if remaining_after_ed >= 15_000 {
                    return SegmentPrompt::SkipEndingWithPostCredits {
                        target_ms: ed_e,
                        has_next: has_next_episode,
                    };
                } else if has_next_episode {
                    return SegmentPrompt::NextEpisodeAtEnding;
                } else {
                    return SegmentPrompt::SkipEndingWithPostCredits {
                        target_ms: ed_e,
                        has_next: false,
                    };
                }
            }
        }

        // 3. Final 25 seconds of episode (when a next episode exists)
        let rem_ms = total_ms.saturating_sub(current_ms);
        if has_next_episode && total_ms > 60_000 && rem_ms <= 25_000 {
            return SegmentPrompt::NextEpisodeNearEnd;
        }

        SegmentPrompt::None
    }
}

/// Tier 1 (0ms, 100% exact): Detect Opening & Ending segments directly from container chapter markers.
/// Supports Openings that appear mid-episode (after a cold open) and Endings followed by post-credits scenes.
pub fn detect_segments_from_chapters(
    chapters: &[ChapterMarker],
    total_ms: i64,
) -> EpisodeSegments {
    let mut seg = EpisodeSegments::default();
    if chapters.is_empty() || total_ms <= 0 {
        return seg;
    }

    for (i, ch) in chapters.iter().enumerate() {
        let start = ch.start_ms.max(0);
        let end = if ch.duration_ms > 0 {
            (start + ch.duration_ms).min(total_ms)
        } else if let Some(next) = chapters.get(i + 1) {
            next.start_ms.min(total_ms)
        } else {
            total_ms
        };
        let dur = end.saturating_sub(start);
        if !(25_000..=240_000).contains(&dur) {
            continue;
        }

        let name_low = ch.name.trim().to_lowercase();
        let in_first_half = start <= (total_ms as f64 * 0.55) as i64;
        let in_second_half = start >= (total_ms as f64 * 0.55) as i64;

        if seg.op_start_ms.is_none() && in_first_half && is_opening_chapter_name(&name_low) {
            seg.op_start_ms = Some(start);
            seg.op_end_ms = Some(end);
        } else if seg.ed_start_ms.is_none() && in_second_half && is_ending_chapter_name(&name_low) {
            seg.ed_start_ms = Some(start);
            seg.ed_end_ms = Some(end);
        }
    }

    seg
}

fn is_opening_chapter_name(low: &str) -> bool {
    let exact = [
        "op",
        "op1",
        "op2",
        "opening",
        "intro",
        "mở đầu",
        "mo dau",
        "opening theme",
        "op theme",
        "title sequence",
    ];
    if exact.iter().any(|k| low == *k) {
        return true;
    }
    low.contains("opening")
        || low.contains("mở đầu")
        || low.contains("nhạc mở")
        || low.starts_with("op ")
        || low.starts_with("op:")
        || low.starts_with("op -")
        || low.starts_with("intro ")
}

fn is_ending_chapter_name(low: &str) -> bool {
    let exact = [
        "ed",
        "ed1",
        "ed2",
        "ending",
        "outro",
        "credits",
        "end credits",
        "kết thúc",
        "ket thuc",
        "ending theme",
        "ed theme",
    ];
    if exact.iter().any(|k| low == *k) {
        return true;
    }
    low.contains("ending")
        || low.contains("credits")
        || low.contains("outro")
        || low.contains("kết thúc")
        || low.contains("nhạc kết")
        || low.starts_with("ed ")
        || low.starts_with("ed:")
        || low.starts_with("ed -")
}

/// Compute compact 1-second 8D spectral-band fingerprints from 8 kHz mono PCM samples.
/// Used for offline cross-episode Opening/Ending matching (immune to differing BGM + dialogue).
pub fn compute_audio_fingerprint(samples_8khz: &[i16]) -> Vec<[f32; 8]> {
    const SR: f32 = 8000.0;
    const FRAME: usize = 8000; // 1 second per fingerprint frame
    const BANDS: [f32; 7] = [120.0, 260.0, 520.0, 1000.0, 1800.0, 2800.0, 3600.0];

    let n_frames = samples_8khz.len() / FRAME;
    let mut out = Vec::with_capacity(n_frames);

    for f in 0..n_frames {
        let slice = &samples_8khz[f * FRAME..(f + 1) * FRAME];
        let mut feat = [0.0_f32; 8];

        // Analyze a contiguous 2000-sample (250ms) center slice at full 8 kHz (zero Nyquist aliasing up to 4 kHz!)
        let sub = &slice[3000..5000];
        for (b_idx, &freq) in BANDS.iter().enumerate() {
            let omega = 2.0 * std::f32::consts::PI * (freq / SR);
            let coeff = 2.0 * omega.cos();
            let mut s1 = 0.0_f32;
            let mut s2 = 0.0_f32;
            for &sample in sub {
                let x = sample as f32 / 32768.0;
                let s0 = x + coeff * s1 - s2;
                s2 = s1;
                s1 = s0;
            }
            let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0);
            feat[b_idx] = (1.0 + power).ln();
        }

        // Feature 7: Zero-crossing rate on the 250ms slice (captures percussive/vocal texture)
        let mut zcr = 0u32;
        for w in sub.windows(2) {
            if (w[0] >= 0) != (w[1] >= 0) {
                zcr += 1;
            }
        }
        feat[7] = (zcr as f32 / sub.len() as f32) * 8.0;

        // Mean-center (Pearson correlation) then L2-normalize so uncorrelated BGM averages ~0.0
        let mean = feat.iter().sum::<f32>() / 8.0;
        for x in &mut feat {
            *x -= mean;
        }
        let norm = feat.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm > 1e-6 {
            for x in &mut feat {
                *x /= norm;
            }
        }
        out.push(feat);
    }

    out
}

/// Diagonal cross-episode fingerprint matcher: finds a contiguous shared theme (`min_len_secs..=max_len_secs`)
/// between Episode A and Episode B at ANY arbitrary offset (handles mid-episode Openings at minute 6+!).
/// Returns `((start_a, end_a), (start_b, end_b))` so BOTH episodes can be cached in SQLite at once.
pub fn find_matching_segment_pair(
    fp_a: &[[f32; 8]],
    fp_b: &[[f32; 8]],
    min_len_secs: usize,
    max_len_secs: usize,
) -> Option<((usize, usize), (usize, usize))> {
    if fp_a.len() < min_len_secs || fp_b.len() < min_len_secs {
        return None;
    }
    const SIM_THRESHOLD: f32 = 0.85;
    const MAX_GAP: usize = 3;

    let mut best: Option<(usize, usize, usize, f32)> = None; // (start_a, start_b, len, avg_sim)
    let len_a = fp_a.len() as isize;
    let len_b = fp_b.len() as isize;

    for offset in -(len_b - min_len_secs as isize)..=(len_a - min_len_secs as isize) {
        let start_a = offset.max(0) as usize;
        let start_b = (-offset).max(0) as usize;
        let diag_len = (fp_a.len() - start_a).min(fp_b.len() - start_b);
        if diag_len < min_len_secs {
            continue;
        }

        let mut run_start = 0usize;
        let mut run_len = 0usize;
        let mut gap = 0usize;
        let mut sim_sum = 0.0_f32;
        let mut sim_hits = 0usize;

        for k in 0..diag_len {
            let dot = dot8(&fp_a[start_a + k], &fp_b[start_b + k]);
            if dot >= SIM_THRESHOLD {
                if run_len == 0 {
                    run_start = k;
                    sim_sum = 0.0;
                    sim_hits = 0;
                }
                run_len = k - run_start + 1;
                gap = 0;
                sim_sum += dot;
                sim_hits += 1;
            } else if run_len > 0 {
                gap += 1;
                if gap > MAX_GAP {
                    let effective_len = run_len.min(max_len_secs);
                    if effective_len >= min_len_secs && sim_hits * 100 >= effective_len * 80 {
                        let avg = sim_sum / sim_hits.max(1) as f32;
                        let score = effective_len as f32 * avg;
                        if best.is_none_or(|b| score > b.2 as f32 * b.3) {
                            best = Some((start_a + run_start, start_b + run_start, effective_len, avg));
                        }
                    }
                    run_len = 0;
                    gap = 0;
                }
            }
        }

        if run_len >= min_len_secs {
            let effective_len = run_len.min(max_len_secs);
            if sim_hits * 100 >= effective_len * 80 {
                let avg = sim_sum / sim_hits.max(1) as f32;
                let score = effective_len as f32 * avg;
                if best.is_none_or(|b| score > b.2 as f32 * b.3) {
                    best = Some((start_a + run_start, start_b + run_start, effective_len, avg));
                }
            }
        }
    }

    best.map(|(sa, sb, len, _)| ((sa, sa + len), (sb, sb + len)))
}

pub fn find_matching_segment(
    fp_a: &[[f32; 8]],
    fp_b: &[[f32; 8]],
    min_len_secs: usize,
    max_len_secs: usize,
) -> Option<(usize, usize)> {
    find_matching_segment_pair(fp_a, fp_b, min_len_secs, max_len_secs).map(|(a, _)| a)
}

#[inline]
fn dot8(a: &[f32; 8], b: &[f32; 8]) -> f32 {
    a[0] * b[0]
        + a[1] * b[1]
        + a[2] * b[2]
        + a[3] * b[3]
        + a[4] * b[4]
        + a[5] * b[5]
        + a[6] * b[6]
        + a[7] * b[7]
}

#[derive(Debug, Clone)]
pub struct SegmentEvent {
    pub video_path: PathBuf,
    pub segments: EpisodeSegments,
    pub sibling_path: Option<PathBuf>,
    pub sibling_segments: Option<EpisodeSegments>,
}

/// Fast non-realtime (~100x speed!) headless 8 kHz mono PCM extraction via libVLC `sout` WAV dump
/// using a reusable `libvlc_instance_t` (eliminates repeated plugin-load overhead).
fn extract_audio_window_8khz(
    api: &'static VlcApi,
    inst: *mut crate::player::vlc_ffi::libvlc_instance_t,
    video_path: &Path,
    start_ms: i64,
    window_secs: usize,
    tag: &str,
    cancel_flag: &AtomicU64,
    gen_id: u64,
) -> Option<Vec<i16>> {
    if inst.is_null() {
        return None;
    }
    let add_opt = api.media_add_option?;
    let c_path = CString::new(video_path.to_string_lossy().as_ref()).ok()?;

    let tmp_wav = std::env::temp_dir().join(format!(
        "fmp_seg_{}_{}_{}_{}.wav",
        std::process::id(),
        gen_id,
        tag,
        start_ms
    ));
    let _ = std::fs::remove_file(&tmp_wav);
    let dst_escaped = tmp_wav
        .to_string_lossy()
        .replace('\\', "/")
        .replace('\'', "\\'");

    let start_sec = (start_ms.max(0) / 1000) as usize;
    let stop_sec = start_sec + window_secs;

    let sout_opt = format!(
        ":sout=#transcode{{vcodec=none,acodec=s16l,channels=1,samplerate=8000}}:std{{access=file,mux=wav,dst='{dst_escaped}'}}"
    );
    let opts = [
        ":no-video".to_string(),
        ":no-sout-video".to_string(),
        format!(":start-time={start_sec}"),
        format!(":stop-time={stop_sec}"),
        sout_opt,
    ];

    unsafe {
        let media = (api.media_new_path)(inst, c_path.as_ptr());
        if media.is_null() {
            return None;
        }
        for o in &opts {
            if let Ok(co) = CString::new(o.as_str()) {
                add_opt(media, co.as_ptr());
            }
        }
        let player = (api.player_new)(inst);
        if player.is_null() {
            (api.media_release)(media);
            return None;
        }
        (api.player_set_media)(player, media);
        (api.media_release)(media);

        if (api.player_play)(player) == 0 {
            let deadline = Instant::now() + Duration::from_secs(20);
            while Instant::now() < deadline && cancel_flag.load(Ordering::Acquire) == gen_id {
                let st = (api.player_get_state)(player);
                if st == 6 || st == 7 {
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
        }

        (api.player_stop)(player);
        (api.player_release)(player);
    }

    let pcm = parse_wav_s16le(&tmp_wav);
    let _ = std::fs::remove_file(&tmp_wav);

    if cancel_flag.load(Ordering::Acquire) != gen_id {
        return None;
    }
    pcm.filter(|v| v.len() >= 8000 * 30)
}

fn create_headless_audio_instance(
    api: &'static VlcApi,
) -> *mut crate::player::vlc_ffi::libvlc_instance_t {
    let args: Vec<CString> = [
        "--no-video",
        "--no-sub-autodetect-file",
        "--no-metadata-network-access",
        "--no-lua",
        "--quiet",
    ]
    .iter()
    .filter_map(|s| CString::new(*s).ok())
    .collect();
    let ptrs: Vec<*const c_char> = args.iter().map(|s| s.as_ptr()).collect();
    // SAFETY: `ptrs` points to valid NUL-terminated C strings outliving `new_instance`.
    unsafe { (api.new_instance)(ptrs.len() as c_int, ptrs.as_ptr()) }
}

/// Thin Send wrapper for a raw `libvlc_instance_t` pointer used strictly by one scoped worker thread at a time.
#[derive(Clone, Copy)]
struct SendVlcInst(*mut crate::player::vlc_ffi::libvlc_instance_t);
unsafe impl Send for SendVlcInst {}

/// Parse 16-bit little-endian PCM samples from the `data` chunk of a WAV file.
fn parse_wav_s16le(path: &Path) -> Option<Vec<i16>> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let chunk_id = &bytes[pos..pos + 4];
        let chunk_sz = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        pos += 8;
        if chunk_id == b"data" {
            let end = (pos + chunk_sz).min(bytes.len());
            let data = &bytes[pos..end];
            let mut out = Vec::with_capacity(data.len() / 2);
            for pair in data.chunks_exact(2) {
                out.push(i16::from_le_bytes([pair[0], pair[1]]));
            }
            return Some(out);
        }
        pos = pos.saturating_add(chunk_sz + (chunk_sz & 1));
    }
    None
}

struct AnalysisRequest {
    gen_id: u64,
    episode_path: PathBuf,
    sibling_path: PathBuf,
    total_ms: i64,
}

/// Non-blocking background worker for Tier-2 offline cross-episode OP/ED audio fingerprinting.
pub struct SegmentAnalysisWorker {
    tx: Option<Sender<AnalysisRequest>>,
    rx: Receiver<SegmentEvent>,
    gen_counter: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

impl SegmentAnalysisWorker {
    pub fn new(vlc_dir: PathBuf, on_done: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (req_tx, req_rx) = mpsc::channel::<AnalysisRequest>();
        let (ev_tx, ev_rx) = mpsc::channel::<SegmentEvent>();
        let gen_counter = Arc::new(AtomicU64::new(0));
        let gen_bg = Arc::clone(&gen_counter);

        let handle = thread::spawn(move || {
            let Ok(api) = VlcApi::global(&vlc_dir) else {
                return;
            };
            // Create 2 reusable headless libVLC instances ONCE for parallel dual-episode extraction!
            let inst_a = SendVlcInst(create_headless_audio_instance(api));
            let inst_b = SendVlcInst(create_headless_audio_instance(api));
            if inst_a.0.is_null() || inst_b.0.is_null() {
                unsafe {
                    if !inst_a.0.is_null() {
                        (api.release_instance)(inst_a.0);
                    }
                    if !inst_b.0.is_null() {
                        (api.release_instance)(inst_b.0);
                    }
                }
                return;
            }

            while let Ok(req) = req_rx.recv() {
                if gen_bg.load(Ordering::Acquire) != req.gen_id {
                    continue;
                }
                let mut seg_a = EpisodeSegments::default();
                let mut seg_b = EpisodeSegments::default();

                // 1. PARALLEL Opening scan (first 9 minutes on 2 CPU threads simultaneously!)
                let op_win_secs = ((req.total_ms / 1000).min(540)).max(0) as usize;
                if op_win_secs >= 90 {
                    let ep_a = &req.episode_path;
                    let ep_b = &req.sibling_path;
                    let gen_ref = &gen_bg;
                    let req_gen = req.gen_id;
                    let (pcm_a, pcm_b) = thread::scope(|s| {
                        let t1 = s.spawn(move || {
                            let h = inst_a;
                            extract_audio_window_8khz(
                                api,
                                h.0,
                                ep_a,
                                0,
                                op_win_secs,
                                "op_a",
                                gen_ref,
                                req_gen,
                            )
                        });
                        let t2 = s.spawn(move || {
                            let h = inst_b;
                            extract_audio_window_8khz(
                                api,
                                h.0,
                                ep_b,
                                0,
                                op_win_secs,
                                "op_b",
                                gen_ref,
                                req_gen,
                            )
                        });
                        (t1.join().ok().flatten(), t2.join().ok().flatten())
                    });

                    if let (Some(pa), Some(pb)) = (pcm_a, pcm_b) {
                        let fp_a = compute_audio_fingerprint(&pa);
                        let fp_b = compute_audio_fingerprint(&pb);
                        if let Some(((sa, ea), (sb, eb))) =
                            find_matching_segment_pair(&fp_a, &fp_b, 45, 130)
                        {
                            seg_a.op_start_ms = Some((sa as i64) * 1000);
                            seg_a.op_end_ms = Some((ea as i64) * 1000);
                            seg_b.op_start_ms = Some((sb as i64) * 1000);
                            seg_b.op_end_ms = Some((eb as i64) * 1000);

                            // Emit Opening IMMEDIATELY so "Bỏ qua Mở đầu" appears 3-4x faster!
                            if gen_bg.load(Ordering::Acquire) == req.gen_id {
                                let _ = ev_tx.send(SegmentEvent {
                                    video_path: req.episode_path.clone(),
                                    segments: seg_a.clone(),
                                    sibling_path: Some(req.sibling_path.clone()),
                                    sibling_segments: Some(seg_b.clone()),
                                });
                                on_done();
                            }
                        }
                    }
                }

                if gen_bg.load(Ordering::Acquire) != req.gen_id {
                    continue;
                }

                // 2. PARALLEL Ending scan (last 5 minutes on 2 CPU threads simultaneously!)
                if req.total_ms > 360_000 {
                    let ed_win_secs = 300usize;
                    let start_ms = (req.total_ms - (ed_win_secs as i64) * 1000).max(0);
                    let ep_a = &req.episode_path;
                    let ep_b = &req.sibling_path;
                    let gen_ref = &gen_bg;
                    let req_gen = req.gen_id;
                    let (pcm_a, pcm_b) = thread::scope(|s| {
                        let t1 = s.spawn(move || {
                            let h = inst_a;
                            extract_audio_window_8khz(
                                api,
                                h.0,
                                ep_a,
                                start_ms,
                                ed_win_secs,
                                "ed_a",
                                gen_ref,
                                req_gen,
                            )
                        });
                        let t2 = s.spawn(move || {
                            let h = inst_b;
                            extract_audio_window_8khz(
                                api,
                                h.0,
                                ep_b,
                                start_ms,
                                ed_win_secs,
                                "ed_b",
                                gen_ref,
                                req_gen,
                            )
                        });
                        (t1.join().ok().flatten(), t2.join().ok().flatten())
                    });

                    if let (Some(pa), Some(pb)) = (pcm_a, pcm_b) {
                        let fp_a = compute_audio_fingerprint(&pa);
                        let fp_b = compute_audio_fingerprint(&pb);
                        if let Some(((sa, ea), (sb, eb))) =
                            find_matching_segment_pair(&fp_a, &fp_b, 45, 135)
                        {
                            seg_a.ed_start_ms = Some(start_ms + (sa as i64) * 1000);
                            seg_a.ed_end_ms = Some(start_ms + (ea as i64) * 1000);
                            seg_b.ed_start_ms = Some(start_ms + (sb as i64) * 1000);
                            seg_b.ed_end_ms = Some(start_ms + (eb as i64) * 1000);

                            if gen_bg.load(Ordering::Acquire) == req.gen_id {
                                let _ = ev_tx.send(SegmentEvent {
                                    video_path: req.episode_path,
                                    segments: seg_a,
                                    sibling_path: Some(req.sibling_path),
                                    sibling_segments: if seg_b.has_any() { Some(seg_b) } else { None },
                                });
                                on_done();
                            }
                        }
                    }
                }
            }

            unsafe {
                (api.release_instance)(inst_a.0);
                (api.release_instance)(inst_b.0);
            }
        });

        Self {
            tx: Some(req_tx),
            rx: ev_rx,
            gen_counter,
            thread: Some(handle),
        }
    }

    pub fn request_analysis(&self, episode_path: PathBuf, sibling_path: PathBuf, total_ms: i64) {
        let gen_id = self.gen_counter.fetch_add(1, Ordering::AcqRel) + 1;
        if let Some(ref tx) = self.tx {
            let _ = tx.send(AnalysisRequest {
                gen_id,
                episode_path,
                sibling_path,
                total_ms,
            });
        }
    }

    pub fn cancel_pending(&self) {
        self.gen_counter.fetch_add(1, Ordering::AcqRel);
    }

    pub fn poll(&self) -> Option<SegmentEvent> {
        self.rx.try_recv().ok()
    }

    pub fn stop(&mut self) {
        self.gen_counter.fetch_add(1, Ordering::AcqRel);
        self.tx = None;
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

impl Drop for SegmentAnalysisWorker {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_mid_episode_opening_and_ending_with_post_credits_from_chapters() {
        let total = 24 * 60 * 1000; // 24 min
        let chapters = vec![
            ChapterMarker { start_ms: 0, duration_ms: 300_000, name: "Cold Open".into() },
            ChapterMarker { start_ms: 300_000, duration_ms: 90_000, name: "Opening".into() },
            ChapterMarker { start_ms: 390_000, duration_ms: 870_000, name: "Main Story".into() },
            ChapterMarker { start_ms: 1_260_000, duration_ms: 90_000, name: "ED".into() },
            ChapterMarker { start_ms: 1_350_000, duration_ms: 90_000, name: "Post-Credits Preview".into() },
        ];
        let seg = detect_segments_from_chapters(&chapters, total);
        assert_eq!(seg.op_start_ms, Some(300_000));
        assert_eq!(seg.op_end_ms, Some(390_000));
        assert_eq!(seg.ed_start_ms, Some(1_260_000));
        assert_eq!(seg.ed_end_ms, Some(1_350_000));

        // Inside mid-episode OP -> SkipOpening (even on rewind!)
        assert_eq!(
            seg.active_prompt(315_000, total, true),
            SegmentPrompt::SkipOpening { target_ms: 390_000 }
        );
        // Outside OP -> None (never shows blindly!)
        assert_eq!(seg.active_prompt(60_000, total, true), SegmentPrompt::None);
        // Inside ED when 90s post-credits follows -> SkipEndingWithPostCredits (never cuts off post-credits!)
        assert_eq!(
            seg.active_prompt(1_275_000, total, true),
            SegmentPrompt::SkipEndingWithPostCredits {
                target_ms: 1_350_000,
                has_next: true
            }
        );
        // Inside final 15s after post-credits -> NextEpisodeNearEnd
        assert_eq!(
            seg.active_prompt(total - 10_000, total, true),
            SegmentPrompt::NextEpisodeNearEnd
        );
    }

    #[test]
    fn cross_episode_audio_fingerprint_finds_shifted_opening_and_ignores_random_bgm() {
        // Synthesize 200 seconds of differing "dialogue/BGM" for Ep A and Ep B,
        // then embed an identical 85-second "Opening theme" at t=20s in Ep A and t=90s in Ep B!
        let make_vec = |seed: usize| -> [f32; 8] {
            let mut v = [0.0_f32; 8];
            for (i, slot) in v.iter_mut().enumerate() {
                let mut x = ((seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
                    ^ ((i as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9));
                x = (x ^ (x >> 30)).wrapping_mul(0x94D0_49BB_1331_11EB);
                x ^= x >> 31;
                *slot = (x % 1000) as f32;
            }
            let mean = v.iter().sum::<f32>() / 8.0;
            for x in &mut v {
                *x -= mean;
            }
            let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            for x in &mut v {
                *x /= n;
            }
            v
        };

        let mut fp_a: Vec<[f32; 8]> = (0..220).map(|t| make_vec(t * 17 + 3)).collect();
        let mut fp_b: Vec<[f32; 8]> = (0..220).map(|t| make_vec(t * 29 + 511)).collect();

        // Identical 85-second theme placed at offset 20s in A and 90s in B
        for k in 0..85 {
            let theme_frame = make_vec(10_000 + k * 7);
            fp_a[20 + k] = theme_frame;
            fp_b[90 + k] = theme_frame;
        }

        let found = find_matching_segment(&fp_a, &fp_b, 50, 120);
        assert_eq!(found, Some((20, 105)));

        // Unrelated episodes with no shared OP must return None
        let fp_c: Vec<[f32; 8]> = (0..220).map(|t| make_vec(t * 43 + 9001)).collect();
        assert_eq!(find_matching_segment(&fp_a, &fp_c, 50, 120), None);
    }
}
