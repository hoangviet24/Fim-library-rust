use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime};

use crate::database::HistoryDatabase;
use crate::security::get_safe_thumbnail_path;

/// Default retention & cache-cap policy for local garbage collection.
pub const THUMB_MAX_AGE_DAYS: u64 = 60;
pub const THUMB_MAX_BYTES: u64 = 150 * 1024 * 1024; // 150 MB LRU cap
pub const SEGMENTS_MAX_AGE_DAYS: u64 = 90;
pub const TEMP_WAV_MAX_AGE_SECS: u64 = 600; // 10 minutes

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CleanupReport {
    pub removed_temp_wavs: usize,
    pub removed_thumbs: usize,
    pub reclaimed_thumb_bytes: u64,
    pub removed_segments: usize,
}

/// Spawn a quiet, low-priority background housekeeper thread 5 seconds after startup
/// so startup latency is strictly 0ms while local cache/DB never bloat indefinitely.
pub fn spawn_background_housekeeper(
    thumb_cache_dir: PathBuf,
    active_video_paths: Vec<PathBuf>,
    db: Option<Arc<HistoryDatabase>>,
) {
    let _ = thread::Builder::new()
        .name("fmp-housekeeper".into())
        .spawn(move || {
            thread::sleep(Duration::from_secs(5));
            let active_thumbs: HashSet<String> = active_video_paths
                .iter()
                .filter_map(|p| get_safe_thumbnail_path(p, &thumb_cache_dir).ok())
                .filter_map(|tp| tp.file_name().and_then(|s| s.to_str()).map(|s| s.to_ascii_lowercase()))
                .collect();

            let mut report = run_local_cleanup(
                &std::env::temp_dir(),
                &thumb_cache_dir,
                &active_thumbs,
                THUMB_MAX_AGE_DAYS,
                THUMB_MAX_BYTES,
            );
            if let Some(ref db_ref) = db {
                report.removed_segments = db_ref
                    .prune_expired_segments(SEGMENTS_MAX_AGE_DAYS)
                    .unwrap_or(0);
            }
            if report.removed_temp_wavs > 0
                || report.removed_thumbs > 0
                || report.removed_segments > 0
            {
                tracing::info!(
                    "[Housekeeper] Cleaned {} temp wav(s), {} thumb(s) ({} KB), {} expired OP/ED segment(s)",
                    report.removed_temp_wavs,
                    report.removed_thumbs,
                    report.reclaimed_thumb_bytes / 1024,
                    report.removed_segments
                );
            }
        });
}

/// Measure current thumbnail cache file count and total size in bytes.
pub fn measure_thumb_cache(thumb_cache_dir: &Path) -> (usize, u64) {
    let Ok(rd) = fs::read_dir(thumb_cache_dir) else {
        return (0, 0);
    };
    let mut count = 0usize;
    let mut bytes = 0u64;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_file() {
            if let Ok(meta) = entry.metadata() {
                count += 1;
                bytes = bytes.saturating_add(meta.len());
            }
        }
    }
    (count, bytes)
}

/// Synchronously clean orphaned temp `fmp_seg_*.wav` files, expired/orphaned thumbnails,
/// and enforce the LRU byte cap on `thumb_cache_dir`. Never touches user video files.
pub fn run_local_cleanup(
    temp_dir: &Path,
    thumb_cache_dir: &Path,
    active_thumb_names: &HashSet<String>,
    thumb_max_age_days: u64,
    thumb_max_bytes: u64,
) -> CleanupReport {
    let mut report = CleanupReport::default();
    let now = SystemTime::now();

    // 1. Clean orphaned `fmp_seg_*.wav` temp files older than 10 minutes
    if let Ok(rd) = fs::read_dir(temp_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            let Some(name) = p.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if name.starts_with("fmp_seg_") && name.ends_with(".wav") {
                let age_secs = entry
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|mt| now.duration_since(mt).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                if age_secs >= TEMP_WAV_MAX_AGE_SECS && fs::remove_file(&p).is_ok() {
                    report.removed_temp_wavs += 1;
                }
            }
        }
    }

    // 2. Clean expired/orphaned JPEG thumbnails + enforce LRU size cap
    if let Ok(rd) = fs::read_dir(thumb_cache_dir) {
        let max_age_secs = thumb_max_age_days.saturating_mul(86_400);
        let mut surviving: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
        let mut total_bytes: u64 = 0;

        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let Some(name_low) = p
                .file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
            else {
                continue;
            };
            // Always clean stale `.tmp` files left from interrupted writes
            if name_low.ends_with(".tmp") {
                if fs::remove_file(&p).is_ok() {
                    report.removed_thumbs += 1;
                }
                continue;
            }
            if !name_low.ends_with(".jpg") {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let size = meta.len();
            let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            let age_secs = now.duration_since(mtime).map(|d| d.as_secs()).unwrap_or(0);
            let is_active = active_thumb_names.contains(&name_low);

            if !is_active && age_secs >= max_age_secs {
                if fs::remove_file(&p).is_ok() {
                    report.removed_thumbs += 1;
                    report.reclaimed_thumb_bytes += size;
                }
            } else {
                total_bytes = total_bytes.saturating_add(size);
                surviving.push((p, size, mtime));
            }
        }

        // Enforce LRU total size cap (oldest files evicted first, preferring non-active)
        if total_bytes > thumb_max_bytes {
            surviving.sort_by(|a, b| {
                let a_act = a
                    .0
                    .file_name()
                    .and_then(|s| s.to_str())
                    .map(|s| active_thumb_names.contains(&s.to_ascii_lowercase()))
                    .unwrap_or(false);
                let b_act = b
                    .0
                    .file_name()
                    .and_then(|s| s.to_str())
                    .map(|s| active_thumb_names.contains(&s.to_ascii_lowercase()))
                    .unwrap_or(false);
                a_act.cmp(&b_act).then_with(|| a.2.cmp(&b.2))
            });
            for (p, sz, _) in surviving {
                if total_bytes <= thumb_max_bytes {
                    break;
                }
                if fs::remove_file(&p).is_ok() {
                    total_bytes = total_bytes.saturating_sub(sz);
                    report.removed_thumbs += 1;
                    report.reclaimed_thumb_bytes += sz;
                }
            }
        }
    }

    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn housekeeper_enforces_lru_cap_and_preserves_active_thumbnails() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = tmp.path().join("thumb_cache");
        fs::create_dir_all(&cache).unwrap();

        let active_p = cache.join("active.jpg");
        let stale1 = cache.join("stale1.jpg");
        let stale2 = cache.join("stale2.jpg");
        let leftover_tmp = cache.join("broken.jpg.tmp");

        fs::write(&active_p, vec![1u8; 400]).unwrap();
        fs::write(&stale1, vec![2u8; 400]).unwrap();
        fs::write(&stale2, vec![3u8; 400]).unwrap();
        fs::write(&leftover_tmp, vec![4u8; 100]).unwrap();

        let mut active = HashSet::new();
        active.insert("active.jpg".to_string());

        // Cap at 500 bytes -> must evict stale1 & stale2 + leftover_tmp, keeping active.jpg!
        let rep = run_local_cleanup(tmp.path(), &cache, &active, 60, 500);
        assert!(active_p.exists(), "Active library thumbnail must be preserved");
        assert!(!stale1.exists());
        assert!(!stale2.exists());
        assert!(!leftover_tmp.exists());
        assert_eq!(rep.removed_thumbs, 3);
        assert_eq!(rep.reclaimed_thumb_bytes, 800);
    }
}
