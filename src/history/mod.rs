use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use crate::database::{HistoryDatabase, HistoryRecord};
use crate::utils::{lexical_clean_abspath, normalize_path_key};

#[derive(Debug, Clone, Copy, Default)]
pub struct WatchProgress {
    pub pos_sec: f64,
    pub pct: f64,
    pub updated_at: f64,
}

/// High-level playback history manager combining fast in-memory lookup with
/// 3-second throttled SQLite WAL persistence and immediate lifecycle flushes.
pub struct HistoryService {
    db: Option<Arc<HistoryDatabase>>,
    /// Map from `norm_path` -> `(display_file_path, WatchProgress)`
    entries: HashMap<String, (PathBuf, WatchProgress)>,
    /// Ordered list of `norm_path` from oldest to newest
    order: Vec<String>,
    last_db_save: Instant,
    seq_counter: f64,
}

impl HistoryService {
    pub fn new(db: Option<Arc<HistoryDatabase>>) -> Self {
        let mut svc = Self {
            db,
            entries: HashMap::new(),
            order: Vec::new(),
            last_db_save: Instant::now(),
            seq_counter: 0.0,
        };
        svc.reload_from_db();
        svc
    }

    pub fn reload_from_db(&mut self) {
        self.entries.clear();
        self.order.clear();
        let Some(ref db) = self.db else { return };
        if let Ok(records) = db.load_all() {
            for HistoryRecord {
                norm_path,
                file_path,
                pos,
                pct,
                updated_at,
            } in records
            {
                self.entries.insert(
                    norm_path.clone(),
                    (
                        PathBuf::from(file_path),
                        WatchProgress {
                            pos_sec: pos,
                            pct,
                            updated_at,
                        },
                    ),
                );
                self.order.push(norm_path);
            }
        }
    }

    pub fn get(&self, file_path: &Path) -> Option<WatchProgress> {
        let key = normalize_path_key(file_path);
        self.entries.get(&key).map(|(_, p)| *p)
    }

    pub fn get_pct(&self, file_path: &Path) -> f64 {
        self.get(file_path).map(|p| p.pct).unwrap_or(0.0)
    }

    pub fn get_resume_seconds(&self, file_path: &Path) -> f64 {
        self.get(file_path).map(|p| p.pos_sec).unwrap_or(0.0)
    }

    fn touch_memory(&mut self, file_path: &Path, pos_sec: f64, pct: f64) {
        let abs = lexical_clean_abspath(file_path);
        let key = normalize_path_key(&abs);
        self.seq_counter += 0.001;
        let progress = WatchProgress {
            pos_sec: pos_sec.max(0.0),
            pct: pct.clamp(0.0, 100.0),
            updated_at: self.seq_counter,
        };
        self.entries.insert(key.clone(), (abs, progress));
        if let Some(pos) = self.order.iter().position(|k| k == &key) {
            self.order.remove(pos);
        }
        self.order.push(key);
    }

    /// Update progress in memory on every UI tick and persist to SQLite every `3.0` seconds.
    pub fn record_tick(&mut self, file_path: &Path, pos_sec: f64, pct: f64) {
        self.touch_memory(file_path, pos_sec, pct);
        if self.last_db_save.elapsed().as_secs_f64() >= 3.0 {
            self.flush_file(file_path);
        }
    }

    /// Immediately persist a specific video's latest progress to SQLite.
    pub fn flush_file(&mut self, file_path: &Path) {
        let key = normalize_path_key(file_path);
        if let Some((ref abs_path, progress)) = self.entries.get(&key) {
            if let Some(ref db) = self.db {
                let _ = db.upsert_progress(abs_path, progress.pos_sec, progress.pct);
            }
            self.last_db_save = Instant::now();
        }
    }

    pub fn rename_video(&mut self, old_path: &Path, new_path: &Path) {
        let old_key = normalize_path_key(old_path);
        let new_abs = lexical_clean_abspath(new_path);
        let new_key = normalize_path_key(&new_abs);

        if let Some((_, progress)) = self.entries.remove(&old_key) {
            self.entries.insert(new_key.clone(), (new_abs, progress));
            for item in &mut self.order {
                if item == &old_key {
                    *item = new_key.clone();
                }
            }
        }
        if let Some(ref db) = self.db {
            let _ = db.rename_entry(old_path, new_path);
        }
    }

    pub fn delete_video(&mut self, file_path: &Path) {
        let key = normalize_path_key(file_path);
        self.entries.remove(&key);
        self.order.retain(|k| k != &key);
        if let Some(ref db) = self.db {
            let _ = db.delete_entry(file_path);
        }
    }

    /// Return up to `limit` most recently watched videos that still exist on disk.
    pub fn recent_existing_videos(&self, limit: usize) -> Vec<(PathBuf, WatchProgress)> {
        let mut out = Vec::with_capacity(limit);
        for key in self.order.iter().rev() {
            if let Some((path, prog)) = self.entries.get(key) {
                if path.is_file() {
                    out.push((path.clone(), *prog));
                    if out.len() >= limit {
                        break;
                    }
                }
            }
        }
        out
    }

    pub fn load_library_folders(&self) -> Vec<PathBuf> {
        self.db
            .as_ref()
            .and_then(|db| db.load_library_folders().ok())
            .unwrap_or_default()
    }

    pub fn add_library_folder(&self, folder: &Path) {
        if let Some(ref db) = self.db {
            let _ = db.add_library_folder(folder);
        }
    }

    pub fn remove_library_folder(&self, folder: &Path) {
        if let Some(ref db) = self.db {
            let _ = db.remove_library_folder(folder);
        }
    }

    pub fn load_hidden_library_videos(&self) -> std::collections::HashSet<String> {
        self.db
            .as_ref()
            .and_then(|db| db.load_hidden_library_videos().ok())
            .unwrap_or_default()
    }

    pub fn hide_library_video(&self, file_path: &Path) {
        if let Some(ref db) = self.db {
            let _ = db.hide_library_video(file_path);
        }
    }

    pub fn unhide_library_video(&self, file_path: &Path) {
        if let Some(ref db) = self.db {
            let _ = db.unhide_library_video(file_path);
        }
    }

    pub fn load_all_settings(&self) -> std::collections::HashMap<String, String> {
        self.db
            .as_ref()
            .and_then(|db| db.load_all_settings().ok())
            .unwrap_or_default()
    }

    pub fn set_setting(&self, key: &str, value: &str) {
        if let Some(ref db) = self.db {
            let _ = db.set_setting(key, value);
        }
    }

    pub fn save_episode_segments(
        &self,
        file_path: &Path,
        op_start_ms: Option<i64>,
        op_end_ms: Option<i64>,
        ed_start_ms: Option<i64>,
        ed_end_ms: Option<i64>,
    ) {
        if let Some(ref db) = self.db {
            let _ = db.save_episode_segments(
                file_path,
                op_start_ms,
                op_end_ms,
                ed_start_ms,
                ed_end_ms,
            );
        }
    }

    pub fn load_episode_segments(
        &self,
        file_path: &Path,
    ) -> Option<(Option<i64>, Option<i64>, Option<i64>, Option<i64>)> {
        self.db
            .as_ref()
            .and_then(|db| db.load_episode_segments(file_path).ok())
            .flatten()
    }

    pub fn prune_expired_segments(&self, max_age_days: u64) -> usize {
        self.db
            .as_ref()
            .and_then(|db| db.prune_expired_segments(max_age_days).ok())
            .unwrap_or(0)
    }

    pub fn count_episode_segments(&self) -> usize {
        self.db
            .as_ref()
            .map(|db| db.count_episode_segments())
            .unwrap_or(0)
    }

    pub fn clear_all_episode_segments(&self) -> usize {
        self.db
            .as_ref()
            .and_then(|db| db.clear_all_episode_segments().ok())
            .unwrap_or(0)
    }

    pub fn load_favorites(&self) -> std::collections::HashSet<String> {
        self.db
            .as_ref()
            .and_then(|db| db.load_favorites().ok())
            .unwrap_or_default()
    }

    pub fn set_favorite(&self, file_path: &Path, is_favorite: bool) {
        if let Some(ref db) = self.db {
            let _ = db.set_favorite(file_path, is_favorite);
        }
    }

    /// Clone underlying `Arc<HistoryDatabase>` for quiet background housekeeping.
    pub fn db_handle(&self) -> Option<Arc<HistoryDatabase>> {
        self.db.as_ref().map(Arc::clone)
    }

    pub fn sync_all_and_close(&mut self, create_final_backup: bool) {
        if let Some(ref db) = self.db {
            let ordered_items: Vec<(PathBuf, f64, f64)> = self
                .order
                .iter()
                .filter_map(|k| {
                    self.entries
                        .get(k)
                        .map(|(p, prog)| (p.clone(), prog.pos_sec, prog.pct))
                })
                .collect();
            let _ = db.sync_save_all(&ordered_items);
            db.close(create_final_backup);
        }
    }
}
