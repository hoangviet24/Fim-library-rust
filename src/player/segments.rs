use std::ffi::{c_char, c_int, c_uint, c_void, CString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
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
    SkipOpening { target_ms: i64 },
    /// Manual quick-skip `+85s` during the opening zone when no exact OP timestamps exist yet.
    QuickSkipOpening { target_ms: i64 },
    /// Inside Ending, and a Post-Credits / Preview scene (`>= 15s`) follows `target_ms`!
    /// Primary action skips to `target_ms` (preserving post-credits); secondary jumps to Next Episode.
    SkipEndingWithPostCredits { target_ms: i64, has_next: bool },
    /// Inside Ending with no post-credits scene remaining (`< 15s` left after ED).
    NextEpisodeAtEnding,
    /// Within the final 30 seconds of an episode (fallback when no ED timestamps are known).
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
    /// Carefully preserves post-credits / preview scenes when `total_ms - ed_end_ms >= 15_000`.
    /// When `hud_visible` is true and no exact OP/ED timestamps exist yet, surfaces a subtle
    /// `+85s` quick-skip pill in the opening/ending zones so series `.mp4` files always have 1-click skip.
    pub fn active_prompt(
        &self,
        current_ms: i64,
        total_ms: i64,
        has_next_episode: bool,
        hud_visible: bool,
    ) -> SegmentPrompt {
        if total_ms <= 0 || current_ms < 0 {
            return SegmentPrompt::None;
        }

        // 1. Inside exact detected Opening (always shown automatically)
        if let (Some(op_s), Some(op_e)) = (self.op_start_ms, self.op_end_ms) {
            if op_e > op_s + 10_000 && current_ms >= op_s && current_ms < op_e - 1_500 {
                return SegmentPrompt::SkipOpening { target_ms: op_e };
            }
        }

        // 2. Inside exact detected Ending (always shown automatically; preserves Post-Credits!)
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

        // 3. Final 30 seconds of episode (always shown automatically if next episode exists)
        let rem_ms = total_ms.saturating_sub(current_ms);
        if has_next_episode && total_ms > 60_000 && rem_ms <= 30_000 {
            return SegmentPrompt::NextEpisodeNearEnd;
        }

        // 4. Smart HUD-hover fallback for `.mp4` files without chapters / before fingerprint completes
        if hud_visible && total_ms > 240_000 {
            // Opening zone (first 4 minutes, auto-hides once skipped or after 4:00)
            if self.op_start_ms.is_none() && current_ms < 240_000 {
                return SegmentPrompt::QuickSkipOpening {
                    target_ms: (current_ms + 85_000).min(total_ms - 5_000),
                };
            }
            // Standard anime Ending zone (last 110s -> 30s)
            if self.ed_start_ms.is_none() && rem_ms <= 110_000 && rem_ms > 30_000 {
                return SegmentPrompt::SkipEndingWithPostCredits {
                    target_ms: (current_ms + 85_000).min(total_ms - 5_000),
                    has_next: has_next_episode,
                };
            }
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

        // Subsample every 4th sample (2000 pts/sec) for ultra-fast Goertzel energy per band
        let step = 4usize;
        let eff_sr = SR / step as f32;
        for (b_idx, &freq) in BANDS.iter().enumerate() {
            let omega = 2.0 * std::f32::consts::PI * (freq / eff_sr);
            let coeff = 2.0 * omega.cos();
            let mut s1 = 0.0_f32;
            let mut s2 = 0.0_f32;
            for &sample in slice.iter().step_by(step) {
                let x = sample as f32 / 32768.0;
                let s0 = x + coeff * s1 - s2;
                s2 = s1;
                s1 = s0;
            }
            let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0);
            feat[b_idx] = (1.0 + power).ln();
        }

        // Feature 7: Zero-crossing rate (captures percussive/vocal texture)
        let mut zcr = 0u32;
        for w in slice.windows(2) {
            if (w[0] >= 0) != (w[1] >= 0) {
                zcr += 1;
            }
        }
        feat[7] = (zcr as f32 / FRAME as f32) * 8.0;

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
/// between Episode A and Episode B at ANY arbitrary offset (handles mid-episode Openings!).
/// Returns `(start_sec_in_a, end_sec_in_a)`.
pub fn find_matching_segment(
    fp_a: &[[f32; 8]],
    fp_b: &[[f32; 8]],
    min_len_secs: usize,
    max_len_secs: usize,
) -> Option<(usize, usize)> {
    if fp_a.len() < min_len_secs || fp_b.len() < min_len_secs {
        return None;
    }
    const SIM_THRESHOLD: f32 = 0.88;
    const MAX_GAP: usize = 3;

    let mut best: Option<(usize, usize, f32)> = None; // (start_a, len, avg_sim)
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
                    if effective_len >= min_len_secs && sim_hits * 100 >= effective_len * 82 {
                        let avg = sim_sum / sim_hits.max(1) as f32;
                        let score = effective_len as f32 * avg;
                        if best.is_none_or(|b| score > b.1 as f32 * b.2) {
                            best = Some((start_a + run_start, effective_len, avg));
                        }
                    }
                    run_len = 0;
                    gap = 0;
                }
            }
        }

        if run_len >= min_len_secs {
            let effective_len = run_len.min(max_len_secs);
            if sim_hits * 100 >= effective_len * 82 {
                let avg = sim_sum / sim_hits.max(1) as f32;
                let score = effective_len as f32 * avg;
                if best.is_none_or(|b| score > b.1 as f32 * b.2) {
                    best = Some((start_a + run_start, effective_len, avg));
                }
            }
        }
    }

    best.map(|(s, len, _)| (s, s + len))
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
}

struct AudioCaptureBuf {
    samples: Mutex<Vec<i16>>,
    max_samples: usize,
    done: AtomicBool,
}

unsafe extern "C" fn audio_cap_play(
    data: *mut c_void,
    samples: *const c_void,
    count: c_uint,
    _pts: i64,
) {
    if data.is_null() || samples.is_null() || count == 0 {
        return;
    }
    let buf = &*(data as *const AudioCaptureBuf);
    if buf.done.load(Ordering::Acquire) {
        return;
    }
    let slice = std::slice::from_raw_parts(samples as *const i16, count as usize);
    if let Ok(mut g) = buf.samples.lock() {
        let rem = buf.max_samples.saturating_sub(g.len());
        if rem == 0 {
            buf.done.store(true, Ordering::Release);
            return;
        }
        let take = rem.min(slice.len());
        g.extend_from_slice(&slice[..take]);
        if g.len() >= buf.max_samples {
            buf.done.store(true, Ordering::Release);
        }
    }
}

/// Extract up to `window_secs` of 8 kHz mono PCM from `video_path` starting at `start_ms`
/// headlessly via libVLC audio callbacks (no speakers, no video decoding).
fn extract_audio_window_8khz(
    api: &'static VlcApi,
    video_path: &Path,
    start_ms: i64,
    window_secs: usize,
    cancel_flag: &AtomicU64,
    gen_id: u64,
) -> Option<Vec<i16>> {
    let (Some(set_cb), Some(set_fmt)) = (api.audio_set_callbacks, api.audio_set_format) else {
        return None;
    };
    let c_path = CString::new(video_path.to_string_lossy().as_ref()).ok()?;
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

    unsafe {
        let inst = (api.new_instance)(ptrs.len() as c_int, ptrs.as_ptr());
        if inst.is_null() {
            return None;
        }
        let media = (api.media_new_path)(inst, c_path.as_ptr());
        if media.is_null() {
            (api.release_instance)(inst);
            return None;
        }
        let player = (api.player_new)(inst);
        if player.is_null() {
            (api.media_release)(media);
            (api.release_instance)(inst);
            return None;
        }

        let cap = Box::new(AudioCaptureBuf {
            samples: Mutex::new(Vec::with_capacity(window_secs * 8000)),
            max_samples: window_secs * 8000,
            done: AtomicBool::new(false),
        });
        let fmt = CString::new("S16N").ok()?;
        set_fmt(player, fmt.as_ptr(), 8000, 1);
        set_cb(
            player,
            Some(audio_cap_play),
            None,
            None,
            None,
            None,
            (&*cap as *const AudioCaptureBuf) as *mut c_void,
        );
        (api.player_set_media)(player, media);
        (api.media_release)(media);

        if (api.player_play)(player) == 0 {
            let _ = (api.player_set_rate)(player, 8.0);
            if start_ms > 0 {
                // Wait briefly until decoder starts before seeking
                let t0 = Instant::now();
                while t0.elapsed() < Duration::from_millis(800) {
                    if (api.player_get_length)(player) > 0 {
                        (api.player_set_time)(player, start_ms);
                        if let Ok(mut g) = cap.samples.lock() {
                            g.clear();
                        }
                        break;
                    }
                    thread::sleep(Duration::from_millis(25));
                }
            }
            let deadline = Instant::now() + Duration::from_secs(45);
            while !cap.done.load(Ordering::Acquire)
                && Instant::now() < deadline
                && cancel_flag.load(Ordering::Acquire) == gen_id
            {
                let st = (api.player_get_state)(player);
                if st == 6 || st == 7 {
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
        }

        (api.player_stop)(player);
        set_cb(player, None, None, None, None, None, std::ptr::null_mut());
        (api.player_release)(player);
        (api.release_instance)(inst);

        if cancel_flag.load(Ordering::Acquire) != gen_id {
            return None;
        }
        let out = cap.samples.lock().ok()?.clone();
        if out.len() >= 8000 * 30 {
            Some(out)
        } else {
            None
        }
    }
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
            while let Ok(req) = req_rx.recv() {
                if gen_bg.load(Ordering::Acquire) != req.gen_id {
                    continue;
                }
                // Analyze first 5 minutes for Opening (handles mid-episode cold opens!)
                let mut seg = EpisodeSegments::default();
                let op_win_secs = ((req.total_ms / 1000).min(300)).max(0) as usize;
                if op_win_secs >= 90 {
                    if let (Some(pcm_a), Some(pcm_b)) = (
                        extract_audio_window_8khz(api, &req.episode_path, 0, op_win_secs, &gen_bg, req.gen_id),
                        extract_audio_window_8khz(api, &req.sibling_path, 0, op_win_secs, &gen_bg, req.gen_id),
                    ) {
                        let fp_a = compute_audio_fingerprint(&pcm_a);
                        let fp_b = compute_audio_fingerprint(&pcm_b);
                        if let Some((s, e)) = find_matching_segment(&fp_a, &fp_b, 50, 125) {
                            seg.op_start_ms = Some((s as i64) * 1000);
                            seg.op_end_ms = Some((e as i64) * 1000);
                        }
                    }
                }

                if gen_bg.load(Ordering::Acquire) != req.gen_id {
                    continue;
                }

                // Analyze last 4 minutes for Ending (preserves post-credits scene after ED!)
                if req.total_ms > 360_000 {
                    let ed_win_secs = 240usize;
                    let start_ms = (req.total_ms - (ed_win_secs as i64) * 1000).max(0);
                    if let (Some(pcm_a), Some(pcm_b)) = (
                        extract_audio_window_8khz(api, &req.episode_path, start_ms, ed_win_secs, &gen_bg, req.gen_id),
                        extract_audio_window_8khz(api, &req.sibling_path, start_ms, ed_win_secs, &gen_bg, req.gen_id),
                    ) {
                        let fp_a = compute_audio_fingerprint(&pcm_a);
                        let fp_b = compute_audio_fingerprint(&pcm_b);
                        if let Some((s, e)) = find_matching_segment(&fp_a, &fp_b, 50, 130) {
                            seg.ed_start_ms = Some(start_ms + (s as i64) * 1000);
                            seg.ed_end_ms = Some(start_ms + (e as i64) * 1000);
                        }
                    }
                }

                if seg.has_any() && gen_bg.load(Ordering::Acquire) == req.gen_id {
                    let _ = ev_tx.send(SegmentEvent {
                        video_path: req.episode_path,
                        segments: seg,
                    });
                    on_done();
                }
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

        // Inside mid-episode OP -> SkipOpening
        assert_eq!(
            seg.active_prompt(315_000, total, true, false),
            SegmentPrompt::SkipOpening { target_ms: 390_000 }
        );
        // Inside ED when 90s post-credits follows -> SkipEndingWithPostCredits (never cuts off post-credits!)
        assert_eq!(
            seg.active_prompt(1_275_000, total, true, false),
            SegmentPrompt::SkipEndingWithPostCredits {
                target_ms: 1_350_000,
                has_next: true
            }
        );
        // Inside final 15s after post-credits -> NextEpisodeNearEnd
        assert_eq!(
            seg.active_prompt(total - 10_000, total, true, false),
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
