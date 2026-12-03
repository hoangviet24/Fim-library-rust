use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::Local;
use rusqlite::{backup::Backup, params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::security::integrity::sha256_file;
use crate::utils::{lexical_clean_abspath, normalize_path_key};

pub const SCHEMA_VERSION: &str = "1";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HistoryRecord {
    pub norm_path: String,
    pub file_path: String,
    pub pos: f64,
    pub pct: f64,
    pub updated_at: f64,
}

#[derive(Debug, Deserialize)]
struct LegacyJsonEntry {
    #[serde(default)]
    pos: f64,
    #[serde(default)]
    pct: f64,
}

fn unix_now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn timestamp_slug() -> String {
    Local::now().format("%Y%m%d_%H%M%S_%6f").to_string()
}

/// Verify SQLite B-Tree integrity (`PRAGMA integrity_check`), required tables (`schema_meta`, `watch_history`),
/// and numeric/string validity of all stored rows.
pub fn verify_database_integrity(db_path: &Path) -> Result<(), String> {
    let meta = fs::metadata(db_path)
        .map_err(|_| "Tệp database không tồn tại hoặc không thể truy cập.".to_string())?;
    if !meta.is_file() || meta.len() == 0 {
        return Err("Tệp database không tồn tại hoặc có kích thước 0 byte.".to_string());
    }

    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("Không thể mở database để kiểm tra: {e}"))?;
    let _ = conn.busy_timeout(Duration::from_secs(3));

    let integrity_res: String = conn
        .query_row("PRAGMA integrity_check;", [], |r| r.get(0))
        .map_err(|e| format!("PRAGMA integrity_check thất bại: {e}"))?;
    if !integrity_res.eq_ignore_ascii_case("ok") {
        return Err(format!("PRAGMA integrity_check thất bại: {integrity_res}"));
    }

    let mut tables = HashSet::new();
    {
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table';")
            .map_err(|e| format!("Lỗi truy vấn bảng hệ thống: {e}"))?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| format!("Lỗi đọc danh sách bảng: {e}"))?;
        for r in rows {
            tables.insert(r.map_err(|e| format!("Lỗi bản ghi bảng: {e}"))?);
        }
    }

    if !tables.contains("watch_history") || !tables.contains("schema_meta") {
        return Err("Thiếu bảng schema_meta hoặc watch_history trong database.".to_string());
    }

    let mut stmt = conn
        .prepare("SELECT norm_path, file_path, pos, pct, updated_at FROM watch_history;")
        .map_err(|e| format!("Lỗi truy vấn watch_history: {e}"))?;
    let mut rows = stmt
        .query([])
        .map_err(|e| format!("Lỗi duyệt watch_history: {e}"))?;

    while let Some(row) = rows
        .next()
        .map_err(|e| format!("Dữ liệu dòng bị hỏng trong watch_history: {e}"))?
    {
        let norm_path: String = row.get(0).map_err(|_| "Dữ liệu norm_path không hợp lệ.".to_string())?;
        let file_path: String = row.get(1).map_err(|_| "Dữ liệu file_path không hợp lệ.".to_string())?;
        let pos: f64 = row.get(2).map_err(|_| "Dữ liệu vị trí phát (pos) bị hỏng.".to_string())?;
        let pct: f64 = row.get(3).map_err(|_| "Dữ liệu phần trăm (pct) bị hỏng.".to_string())?;
        let updated_at: f64 = row
            .get(4)
            .map_err(|_| "Dữ liệu thời gian cập nhật bị hỏng.".to_string())?;

        if norm_path.trim().is_empty() || file_path.trim().is_empty() {
            return Err("Dữ liệu đường dẫn trống trong watch_history.".to_string());
        }
        if !pos.is_finite() || pos < 0.0 {
            return Err("Dữ liệu vị trí phát (pos) nằm ngoài phạm vi hợp lệ.".to_string());
        }
        if !pct.is_finite() || !(0.0..=100.0).contains(&pct) {
            return Err("Dữ liệu phần trăm (pct) nằm ngoài phạm vi 0..=100.".to_string());
        }
        if !updated_at.is_finite() {
            return Err("Dữ liệu updated_at không hợp lệ.".to_string());
        }
    }

    Ok(())
}

/// Protected local SQLite watch-history database with WAL, ACID transactions,
/// SHA-256 verified backups, corruption quarantine/recovery, and one-time legacy JSON migration.
pub struct HistoryDatabase {
    db_path: PathBuf,
    backup_dir: PathBuf,
    legacy_json_path: Option<PathBuf>,
    max_backups: usize,
    conn: Mutex<Option<Connection>>,
    last_recovery_event: Mutex<Option<String>>,
}

impl HistoryDatabase {
    pub fn open(
        db_path: impl AsRef<Path>,
        backup_dir: impl AsRef<Path>,
        legacy_json_path: Option<PathBuf>,
        max_backups: usize,
    ) -> Result<Self, String> {
        let abs_db = lexical_clean_abspath(db_path.as_ref());
        let abs_backup = lexical_clean_abspath(backup_dir.as_ref());
        let abs_json = legacy_json_path.map(|p| lexical_clean_abspath(&p));

        if let Some(parent) = abs_db.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Không thể tạo thư mục DB: {e}"))?;
        }
        fs::create_dir_all(&abs_backup)
            .map_err(|e| format!("Không thể tạo thư mục sao lưu: {e}"))?;

        let db = Self {
            db_path: abs_db,
            backup_dir: abs_backup,
            legacy_json_path: abs_json,
            max_backups: max_backups.max(1),
            conn: Mutex::new(None),
            last_recovery_event: Mutex::new(None),
        };
        db.initialize()?;
        Ok(db)
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn backup_dir(&self) -> &Path {
        &self.backup_dir
    }

    pub fn last_recovery_event(&self) -> Option<String> {
        self.last_recovery_event.lock().ok().and_then(|g| g.clone())
    }

    fn open_configured_connection(path: &Path) -> Result<Connection, String> {
        let conn = Connection::open(path).map_err(|e| format!("Lỗi mở SQLite: {e}"))?;
        conn.busy_timeout(Duration::from_secs(5))
            .map_err(|e| format!("Lỗi cấu hình busy_timeout: {e}"))?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=FULL;
             PRAGMA temp_store=MEMORY;
             PRAGMA foreign_keys=ON;",
        )
        .map_err(|e| format!("Lỗi cấu hình PRAGMA SQLite: {e}"))?;
        Ok(conn)
    }

    fn ensure_schema(conn: &mut Connection) -> Result<(), String> {
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("Không thể mở transaction khởi tạo schema: {e}"))?;

        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS watch_history (
                norm_path TEXT PRIMARY KEY,
                file_path TEXT NOT NULL,
                pos REAL NOT NULL CHECK(pos >= 0),
                pct REAL NOT NULL CHECK(pct >= 0 AND pct <= 100),
                updated_at REAL NOT NULL
            );
            CREATE TABLE IF NOT EXISTS library_folders (
                norm_path TEXT PRIMARY KEY,
                folder_path TEXT NOT NULL,
                added_at REAL NOT NULL
            );
            CREATE TABLE IF NOT EXISTS library_hidden (
                norm_path TEXT PRIMARY KEY,
                hidden_at REAL NOT NULL
            );
            CREATE TABLE IF NOT EXISTS app_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS episode_segments (
                norm_path TEXT PRIMARY KEY,
                op_start_ms INTEGER,
                op_end_ms INTEGER,
                ed_start_ms INTEGER,
                ed_end_ms INTEGER,
                updated_at REAL NOT NULL
            );
            CREATE TABLE IF NOT EXISTS library_favorites (
                norm_path TEXT PRIMARY KEY,
                added_at REAL NOT NULL
            );",
        )
        .map_err(|e| format!("Lỗi tạo bảng schema: {e}"))?;

        // Check existing schema_version for forward/backward compatibility
        let existing_ver: Option<String> = tx
            .query_row(
                "SELECT value FROM schema_meta WHERE key = 'schema_version';",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("Lỗi đọc schema_version: {e}"))?;

        if existing_ver.is_none() {
            tx.execute(
                "INSERT OR REPLACE INTO schema_meta(key, value) VALUES ('schema_version', ?1);",
                params![SCHEMA_VERSION],
            )
            .map_err(|e| format!("Lỗi ghi schema_version: {e}"))?;
        }

        tx.commit()
            .map_err(|e| format!("Lỗi commit schema SQLite: {e}"))?;
        Ok(())
    }

    fn initialize(&self) -> Result<(), String> {
        if self.db_path.exists() {
            if let Err(reason) = verify_database_integrity(&self.db_path) {
                let (restored, msg) = self.recover_from_backup(&reason);
                if let Ok(mut guard) = self.last_recovery_event.lock() {
                    *guard = Some(if restored {
                        format!("restored: {msg}")
                    } else {
                        format!("fresh_reset: {msg}")
                    });
                }
            }
        }

        let mut conn = Self::open_configured_connection(&self.db_path)?;
        Self::ensure_schema(&mut conn)?;

        let row_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM watch_history;", [], |r| r.get(0))
            .unwrap_or(0);

        {
            let mut guard = self.conn.lock().map_err(|_| "Lock poisoned".to_string())?;
            *guard = Some(conn);
        }

        if row_count == 0 {
            if let Some(ref json_path) = self.legacy_json_path {
                if json_path.is_file() {
                    self.migrate_legacy_json(json_path);
                }
            }
        } else if self.list_backups().is_empty() {
            let _ = self.create_backup();
        }

        Ok(())
    }

    fn migrate_legacy_json(&self, json_path: &Path) {
        let slug = timestamp_slug();
        let raw_text = match fs::read_to_string(json_path) {
            Ok(s) => s,
            Err(_) => return,
        };

        let parsed: serde_json::Map<String, serde_json::Value> = match serde_json::from_str(&raw_text) {
            Ok(serde_json::Value::Object(map)) => map,
            _ => {
                let corrupt_dst = PathBuf::from(format!("{}.corrupt.{slug}", json_path.display()));
                let _ = fs::rename(json_path, corrupt_dst);
                return;
            }
        };

        let now_base = unix_now_secs() - (parsed.len().max(1) as f64);
        let mut valid_rows = Vec::new();

        for (idx, (path_key, val)) in parsed.into_iter().enumerate() {
            if path_key.trim().is_empty() {
                continue;
            }
            let Ok(entry) = serde_json::from_value::<LegacyJsonEntry>(val) else {
                continue;
            };
            if !entry.pos.is_finite() || !entry.pct.is_finite() {
                continue;
            }
            let abs_p = lexical_clean_abspath(Path::new(&path_key));
            let norm_p = normalize_path_key(&abs_p);
            let pos = entry.pos.max(0.0);
            let pct = entry.pct.clamp(0.0, 100.0);
            valid_rows.push(HistoryRecord {
                norm_path: norm_p,
                file_path: abs_p.to_string_lossy().to_string(),
                pos,
                pct,
                updated_at: now_base + (idx as f64) * 0.001,
            });
        }

        if !valid_rows.is_empty() {
            let _ = self.with_immediate_tx(|tx| {
                for row in &valid_rows {
                    tx.execute(
                        "INSERT OR REPLACE INTO watch_history(norm_path, file_path, pos, pct, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5);",
                        params![row.norm_path, row.file_path, row.pos, row.pct, row.updated_at],
                    )?;
                }
                Ok(())
            });
            let _ = self.create_backup();
        }

        let migrated_bak = PathBuf::from(format!("{}.migrated.bak", json_path.display()));
        let _ = fs::rename(json_path, migrated_bak);
    }

    fn with_immediate_tx<F, T>(&self, f: F) -> Result<T, String>
    where
        F: FnOnce(&rusqlite::Transaction<'_>) -> rusqlite::Result<T>,
    {
        let mut guard = self.conn.lock().map_err(|_| "Database mutex poisoned".to_string())?;
        if guard.is_none() {
            *guard = Some(Self::open_configured_connection(&self.db_path)?);
        }
        let conn = guard.as_mut().ok_or_else(|| "Database unavailable".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("Lỗi bắt đầu transaction: {e}"))?;
        let out = f(&tx).map_err(|e| format!("Lỗi thực thi SQL: {e}"))?;
        tx.commit().map_err(|e| format!("Lỗi commit SQL: {e}"))?;
        Ok(out)
    }

    pub fn load_all(&self) -> Result<Vec<HistoryRecord>, String> {
        let mut guard = self.conn.lock().map_err(|_| "Database mutex poisoned".to_string())?;
        if guard.is_none() {
            *guard = Some(Self::open_configured_connection(&self.db_path)?);
        }
        let conn = guard.as_ref().ok_or_else(|| "Database unavailable".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT norm_path, file_path, pos, pct, updated_at
                 FROM watch_history
                 ORDER BY updated_at ASC, rowid ASC;",
            )
            .map_err(|e| format!("Lỗi chuẩn bị truy vấn load_all: {e}"))?;

        let rows = stmt
            .query_map([], |r| {
                Ok(HistoryRecord {
                    norm_path: r.get(0)?,
                    file_path: r.get(1)?,
                    pos: r.get(2)?,
                    pct: r.get(3)?,
                    updated_at: r.get(4)?,
                })
            })
            .map_err(|e| format!("Lỗi đọc watch_history: {e}"))?;

        let mut records = Vec::new();
        for r in rows {
            if let Ok(rec) = r {
                records.push(rec);
            }
        }
        Ok(records)
    }

    pub fn upsert_progress(&self, file_path: &Path, pos: f64, pct: f64) -> Result<(), String> {
        if file_path.as_os_str().is_empty() {
            return Ok(());
        }
        let pos_clean = if pos.is_finite() { pos.max(0.0) } else { 0.0 };
        let pct_clean = if pct.is_finite() {
            pct.clamp(0.0, 100.0)
        } else {
            0.0
        };
        let abs_p = lexical_clean_abspath(file_path);
        let abs_str = abs_p.to_string_lossy().to_string();
        let norm_p = normalize_path_key(&abs_p);
        let now = unix_now_secs();

        self.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO watch_history(norm_path, file_path, pos, pct, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(norm_path) DO UPDATE SET
                     file_path = excluded.file_path,
                     pos = excluded.pos,
                     pct = excluded.pct,
                     updated_at = excluded.updated_at;",
                params![norm_p, abs_str, pos_clean, pct_clean, now],
            )?;
            Ok(())
        })
    }

    pub fn sync_save_all(&self, items: &[(PathBuf, f64, f64)]) -> Result<(), String> {
        let now = unix_now_secs();
        let base_ts = now - (items.len().max(1) as f64) * 0.001;
        let mut normalized = Vec::with_capacity(items.len());

        for (idx, (raw_path, pos, pct)) in items.iter().enumerate() {
            if raw_path.as_os_str().is_empty() || !pos.is_finite() || !pct.is_finite() {
                continue;
            }
            let abs_p = lexical_clean_abspath(raw_path);
            normalized.push(HistoryRecord {
                norm_path: normalize_path_key(&abs_p),
                file_path: abs_p.to_string_lossy().to_string(),
                pos: pos.max(0.0),
                pct: pct.clamp(0.0, 100.0),
                updated_at: base_ts + (idx as f64) * 0.001,
            });
        }

        self.with_immediate_tx(|tx| {
            let mut existing_keys = HashSet::new();
            {
                let mut stmt = tx.prepare("SELECT norm_path FROM watch_history;")?;
                let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
                for r in rows.flatten() {
                    existing_keys.insert(r);
                }
            }

            let new_keys: HashSet<String> = normalized.iter().map(|i| i.norm_path.clone()).collect();
            for rk in existing_keys.difference(&new_keys) {
                tx.execute("DELETE FROM watch_history WHERE norm_path = ?1;", params![rk])?;
            }

            for item in &normalized {
                tx.execute(
                    "INSERT INTO watch_history(norm_path, file_path, pos, pct, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(norm_path) DO UPDATE SET
                         file_path = excluded.file_path,
                         pos = excluded.pos,
                         pct = excluded.pct,
                         updated_at = excluded.updated_at;",
                    params![
                        item.norm_path,
                        item.file_path,
                        item.pos,
                        item.pct,
                        item.updated_at
                    ],
                )?;
            }
            Ok(())
        })
    }

    pub fn rename_entry(&self, old_path: &Path, new_path: &Path) -> Result<(), String> {
        let old_abs = lexical_clean_abspath(old_path);
        let new_abs = lexical_clean_abspath(new_path);
        let old_norm = normalize_path_key(&old_abs);
        let new_norm = normalize_path_key(&new_abs);
        let new_str = new_abs.to_string_lossy().to_string();
        let now = unix_now_secs();

        self.with_immediate_tx(|tx| {
            let existing: Option<(f64, f64)> = tx
                .query_row(
                    "SELECT pos, pct FROM watch_history WHERE norm_path = ?1;",
                    params![old_norm],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;

            if let Some((pos, pct)) = existing {
                tx.execute(
                    "DELETE FROM watch_history WHERE norm_path = ?1;",
                    params![old_norm],
                )?;
                tx.execute(
                    "INSERT OR REPLACE INTO watch_history(norm_path, file_path, pos, pct, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5);",
                    params![new_norm, new_str, pos, pct, now],
                )?;
            }
            Ok(())
        })
    }

    pub fn delete_entry(&self, file_path: &Path) -> Result<(), String> {
        let norm_p = normalize_path_key(file_path);
        self.with_immediate_tx(|tx| {
            tx.execute(
                "DELETE FROM watch_history WHERE norm_path = ?1;",
                params![norm_p],
            )?;
            Ok(())
        })
    }

    /// Load persisted user-selected Film Library folders ordered by oldest added first.
    pub fn load_library_folders(&self) -> Result<Vec<PathBuf>, String> {
        let guard = self.conn.lock().map_err(|_| "Lock poisoned".to_string())?;
        let conn = guard
            .as_ref()
            .ok_or_else(|| "Database chưa sẵn sàng.".to_string())?;
        let mut stmt = conn
            .prepare("SELECT folder_path FROM library_folders ORDER BY added_at ASC;")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows.flatten() {
            if !r.trim().is_empty() {
                out.push(PathBuf::from(r));
            }
        }
        Ok(out)
    }

    /// Persist a user-authorized Film Library folder into SQLite.
    pub fn add_library_folder(&self, folder_path: &Path) -> Result<(), String> {
        let abs_p = lexical_clean_abspath(folder_path);
        let norm_p = normalize_path_key(&abs_p);
        let now = unix_now_secs();
        self.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO library_folders(norm_path, folder_path, added_at)
                 VALUES (?1, ?2, ?3);",
                params![norm_p, abs_p.to_string_lossy().to_string(), now],
            )?;
            Ok(())
        })
    }

    /// Remove a Film Library folder from SQLite (never touches files on disk).
    pub fn remove_library_folder(&self, folder_path: &Path) -> Result<(), String> {
        let abs_p = lexical_clean_abspath(folder_path);
        let norm_p = normalize_path_key(&abs_p);
        self.with_immediate_tx(|tx| {
            tx.execute(
                "DELETE FROM library_folders WHERE norm_path = ?1;",
                params![norm_p],
            )?;
            Ok(())
        })
    }

    /// Load normalized paths of videos the user removed from the Film Library view (file kept on disk).
    pub fn load_hidden_library_videos(&self) -> Result<HashSet<String>, String> {
        let guard = self.conn.lock().map_err(|_| "Lock poisoned".to_string())?;
        let conn = guard
            .as_ref()
            .ok_or_else(|| "Database chưa sẵn sàng.".to_string())?;
        let mut stmt = conn
            .prepare("SELECT norm_path FROM library_hidden;")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    /// Hide a video from the Film Library list without deleting it from disk.
    pub fn hide_library_video(&self, file_path: &Path) -> Result<(), String> {
        let abs_p = lexical_clean_abspath(file_path);
        let norm_p = normalize_path_key(&abs_p);
        let now = unix_now_secs();
        self.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO library_hidden(norm_path, hidden_at) VALUES (?1, ?2);",
                params![norm_p, now],
            )?;
            Ok(())
        })
    }

    /// Unhide a video (e.g., if user explicitly re-adds or opens it).
    pub fn unhide_library_video(&self, file_path: &Path) -> Result<(), String> {
        let abs_p = lexical_clean_abspath(file_path);
        let norm_p = normalize_path_key(&abs_p);
        self.with_immediate_tx(|tx| {
            tx.execute(
                "DELETE FROM library_hidden WHERE norm_path = ?1;",
                params![norm_p],
            )?;
            Ok(())
        })
    }

    /// Persist a lightweight key/value user preference in `app_settings`.
    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), String> {
        if key.trim().is_empty() {
            return Ok(());
        }
        self.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO app_settings(key, value) VALUES (?1, ?2);",
                params![key, value],
            )?;
            Ok(())
        })
    }

    /// Load all persisted user preferences from `app_settings`.
    pub fn load_all_settings(&self) -> Result<std::collections::HashMap<String, String>, String> {
        let guard = self.conn.lock().map_err(|_| "Lock poisoned".to_string())?;
        let Some(conn) = guard.as_ref() else {
            return Ok(std::collections::HashMap::new());
        };
        let mut stmt = conn
            .prepare("SELECT key, value FROM app_settings;")
            .map_err(|e| format!("Lỗi đọc app_settings: {e}"))?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| format!("Lỗi duyệt app_settings: {e}"))?;
        let mut out = std::collections::HashMap::new();
        for row in rows.flatten() {
            out.insert(row.0, row.1);
        }
        Ok(out)
    }

    /// Persist detected Opening/Ending segment timestamps (in ms) for an episode.
    pub fn save_episode_segments(
        &self,
        file_path: &Path,
        op_start_ms: Option<i64>,
        op_end_ms: Option<i64>,
        ed_start_ms: Option<i64>,
        ed_end_ms: Option<i64>,
    ) -> Result<(), String> {
        let abs_p = lexical_clean_abspath(file_path);
        let norm_p = normalize_path_key(&abs_p);
        let now = unix_now_secs();
        self.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO episode_segments(norm_path, op_start_ms, op_end_ms, ed_start_ms, ed_end_ms, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6);",
                params![norm_p, op_start_ms, op_end_ms, ed_start_ms, ed_end_ms, now],
            )?;
            Ok(())
        })
    }

    /// Load cached Opening/Ending timestamps `(op_start, op_end, ed_start, ed_end)` for an episode,
    /// refreshing `updated_at` so actively rewatched episodes are never expired by retention cleanup.
    pub fn load_episode_segments(
        &self,
        file_path: &Path,
    ) -> Result<Option<(Option<i64>, Option<i64>, Option<i64>, Option<i64>)>, String> {
        let abs_p = lexical_clean_abspath(file_path);
        let norm_p = normalize_path_key(&abs_p);
        let guard = self.conn.lock().map_err(|_| "Lock poisoned".to_string())?;
        let Some(conn) = guard.as_ref() else {
            return Ok(None);
        };
        let row = conn
            .query_row(
                "SELECT op_start_ms, op_end_ms, ed_start_ms, ed_end_ms FROM episode_segments WHERE norm_path = ?1;",
                params![norm_p],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .map_err(|e| format!("Lỗi đọc episode_segments: {e}"))?;
        if row.is_some() {
            let now = unix_now_secs();
            let _ = conn.execute(
                "UPDATE episode_segments SET updated_at = ?1 WHERE norm_path = ?2;",
                params![now, norm_p],
            );
        }
        Ok(row)
    }

    /// Delete stale `episode_segments` records older than `max_age_days` and checkpoint WAL.
    pub fn prune_expired_segments(&self, max_age_days: u64) -> Result<usize, String> {
        let cutoff = unix_now_secs() - (max_age_days as f64) * 86_400.0;
        let removed = self.with_immediate_tx(|tx| {
            let n = tx.execute(
                "DELETE FROM episode_segments WHERE updated_at < ?1;",
                params![cutoff],
            )?;
            Ok(n)
        })?;
        if let Ok(guard) = self.conn.lock() {
            if let Some(conn) = guard.as_ref() {
                let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
            }
        }
        Ok(removed)
    }

    pub fn count_episode_segments(&self) -> usize {
        let Ok(guard) = self.conn.lock() else {
            return 0;
        };
        let Some(conn) = guard.as_ref() else {
            return 0;
        };
        conn.query_row("SELECT COUNT(*) FROM episode_segments;", [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap_or(0)
        .max(0) as usize
    }

    pub fn clear_all_episode_segments(&self) -> Result<usize, String> {
        let removed = self.with_immediate_tx(|tx| {
            let n = tx.execute("DELETE FROM episode_segments;", [])?;
            Ok(n)
        })?;
        Ok(removed)
    }

    pub fn load_favorites(&self) -> Result<HashSet<String>, String> {
        let guard = self.conn.lock().map_err(|_| "Lock poisoned".to_string())?;
        let Some(conn) = guard.as_ref() else {
            return Ok(HashSet::new());
        };
        let mut stmt = conn
            .prepare("SELECT norm_path FROM library_favorites;")
            .map_err(|e| format!("Lỗi đọc library_favorites: {e}"))?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| format!("Lỗi duyệt library_favorites: {e}"))?;
        let mut out = HashSet::new();
        for k in rows.flatten() {
            out.insert(k);
        }
        Ok(out)
    }

    pub fn set_favorite(&self, file_path: &Path, is_favorite: bool) -> Result<(), String> {
        let abs_p = lexical_clean_abspath(file_path);
        let norm_p = normalize_path_key(&abs_p);
        let now = unix_now_secs();
        self.with_immediate_tx(|tx| {
            if is_favorite {
                tx.execute(
                    "INSERT OR REPLACE INTO library_favorites(norm_path, added_at) VALUES (?1, ?2);",
                    params![norm_p, now],
                )?;
            } else {
                tx.execute(
                    "DELETE FROM library_favorites WHERE norm_path = ?1;",
                    params![norm_p],
                )?;
            }
            Ok(())
        })
    }

    pub fn reconcile_missing_files(&self) -> Result<Vec<PathBuf>, String> {
        let mut removed = Vec::new();
        self.with_immediate_tx(|tx| {
            let entries: Vec<(String, String)> = {
                let mut stmt = tx.prepare("SELECT norm_path, file_path FROM watch_history;")?;
                let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                rows.flatten().collect()
            };
            for (norm_p, file_p) in entries {
                let p = PathBuf::from(&file_p);
                if !p.exists() {
                    tx.execute(
                        "DELETE FROM watch_history WHERE norm_path = ?1;",
                        params![norm_p],
                    )?;
                    removed.push(p);
                }
            }
            Ok(())
        })?;
        Ok(removed)
    }

    pub fn list_backups(&self) -> Vec<PathBuf> {
        let Ok(rd) = fs::read_dir(&self.backup_dir) else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.starts_with("library_") && n.ends_with(".db"))
                    .unwrap_or(false)
            })
            .collect();
        files.sort_by(|a, b| b.cmp(a));
        files
    }

    /// Create an atomic online SQLite backup accompanied by a `.sha256` sidecar file,
    /// pruning older backups beyond `self.max_backups`.
    pub fn create_backup(&self) -> Option<PathBuf> {
        let guard = self.conn.lock().ok()?;
        let src_conn = guard.as_ref()?;
        fs::create_dir_all(&self.backup_dir).ok()?;

        let slug = timestamp_slug();
        let tmp_bak = self.backup_dir.join(format!(".tmp_library_{slug}.db"));
        let final_bak = self.backup_dir.join(format!("library_{slug}.db"));
        let sha_path = PathBuf::from(format!("{}.sha256", final_bak.display()));
        let tmp_sha = PathBuf::from(format!("{}.tmp", sha_path.display()));

        let _ = src_conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");

        let backup_ok = (|| -> Result<(), String> {
            {
                let mut dst_conn = Connection::open(&tmp_bak).map_err(|e| e.to_string())?;
                let backup = Backup::new(src_conn, &mut dst_conn).map_err(|e| e.to_string())?;
                backup
                    .run_to_completion(100, Duration::from_millis(10), None)
                    .map_err(|e| e.to_string())?;
            }
            verify_database_integrity(&tmp_bak)?;
            let digest = sha256_file(&tmp_bak).map_err(|e| e.to_string())?;
            fs::write(&tmp_sha, digest.as_bytes()).map_err(|e| e.to_string())?;
            fs::rename(&tmp_bak, &final_bak).map_err(|e| e.to_string())?;
            fs::rename(&tmp_sha, &sha_path).map_err(|e| e.to_string())?;
            Ok(())
        })();

        if backup_ok.is_err() {
            let _ = fs::remove_file(&tmp_bak);
            let _ = fs::remove_file(&tmp_sha);
            return None;
        }

        let all_backups = self.list_backups();
        for stale in all_backups.into_iter().skip(self.max_backups) {
            let stale_sha = PathBuf::from(format!("{}.sha256", stale.display()));
            let _ = fs::remove_file(&stale);
            let _ = fs::remove_file(&stale_sha);
        }

        Some(final_bak)
    }

    fn quarantine_corrupt_db(&self) {
        let slug = timestamp_slug();
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let src = PathBuf::from(format!("{}{suffix}", self.db_path.display()));
            if src.exists() {
                let dst = PathBuf::from(format!("{}.corrupt.{slug}{suffix}", self.db_path.display()));
                if fs::rename(&src, &dst).is_err() {
                    let _ = fs::remove_file(&src);
                }
            }
        }
    }

    /// Quarantine a corrupt `library.db` and restore from the newest valid SHA-256-checked backup.
    pub fn recover_from_backup(&self, reason: &str) -> (bool, String) {
        if let Ok(mut guard) = self.conn.lock() {
            *guard = None;
        }
        self.quarantine_corrupt_db();

        for bak in self.list_backups() {
            let sha_sidecar = PathBuf::from(format!("{}.sha256", bak.display()));
            if sha_sidecar.is_file() {
                let expected = fs::read_to_string(&sha_sidecar)
                    .unwrap_or_default()
                    .trim()
                    .to_ascii_lowercase();
                let actual = sha256_file(&bak).unwrap_or_default().to_ascii_lowercase();
                if expected.is_empty() || actual != expected {
                    continue;
                }
            }

            if verify_database_integrity(&bak).is_err() {
                continue;
            }

            let tmp_restore = PathBuf::from(format!("{}.restore.tmp", self.db_path.display()));
            if fs::copy(&bak, &tmp_restore).is_ok() {
                if verify_database_integrity(&tmp_restore).is_ok()
                    && fs::rename(&tmp_restore, &self.db_path).is_ok()
                {
                    let name = bak
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("backup");
                    return (true, format!("Khôi phục thành công từ bản sao lưu {name}"));
                }
                let _ = fs::remove_file(&tmp_restore);
            }
        }

        (
            false,
            format!(
                "Không có backup hợp lệ khả dụng (nguyên nhân DB lỗi: {reason}). Đã khởi tạo database mới sạch."
            ),
        )
    }

    pub fn close(&self, create_final_backup: bool) {
        if create_final_backup {
            let _ = self.create_backup();
        }
        if let Ok(mut guard) = self.conn.lock() {
            *guard = None;
        }
    }
}
