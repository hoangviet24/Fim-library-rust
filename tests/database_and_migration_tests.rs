use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fluent_media_player::database::{verify_database_integrity, HistoryDatabase};
use fluent_media_player::history::HistoryService;
use fluent_media_player::playlist::PlaylistManager;
use tempfile::tempdir;

#[test]
fn test_legacy_json_migration_and_sqlite_acid_operations() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("library.db");
    let backup_dir = dir.path().join("backups");
    let json_path = dir.path().join("video_history.json");

    let sample_json = r#"{
        "D:/Anime\\Black Torch - Tập 01.mp4": { "pos": 142.5, "pct": 24.5 },
        "D:/Anime\\Black Torch - Tập 02.mp4": { "pos": 880.0, "pct": 95.0 },
        "corrupt_entry": "not_an_object"
    }"#;
    fs::write(&json_path, sample_json).unwrap();

    let db = Arc::new(
        HistoryDatabase::open(&db_path, &backup_dir, Some(json_path.clone()), 5).unwrap(),
    );
    verify_database_integrity(&db_path).unwrap();

    // Legacy JSON must be migrated once and archived to `.migrated.bak`
    assert!(!json_path.exists());
    assert!(dir.path().join("video_history.json.migrated.bak").is_file());
    assert!(!db.list_backups().is_empty());

    let mut svc = HistoryService::new(Some(Arc::clone(&db)));
    assert!(
        (svc.get_resume_seconds(Path::new(r"d:\anime\black torch - tập 01.mp4")) - 142.5).abs()
            < 0.01
    );
    assert!((svc.get_pct(Path::new(r"D:\Anime\Black Torch - Tập 02.mp4")) - 95.0).abs() < 0.01);

    // Upsert, Rename, Delete synchronization
    let ep3 = dir.path().join("ep03.mp4");
    fs::write(&ep3, b"\x00\x00\x00\x18ftypmp42").unwrap();
    svc.record_tick(&ep3, 60.0, 50.0);
    svc.flush_file(&ep3);

    let recent = svc.recent_existing_videos(3);
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].0, ep3);

    let ep3_renamed = dir.path().join("ep03_new.mp4");
    fs::rename(&ep3, &ep3_renamed).unwrap();
    svc.rename_video(&ep3, &ep3_renamed);
    assert_eq!(svc.get_pct(&ep3), 0.0);
    assert!((svc.get_pct(&ep3_renamed) - 50.0).abs() < 0.01);

    svc.delete_video(&ep3_renamed);
    assert_eq!(svc.get_pct(&ep3_renamed), 0.0);
    svc.sync_all_and_close(true);
}

#[test]
fn test_database_corruption_quarantine_and_sha256_backup_recovery() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("library.db");
    let backup_dir = dir.path().join("backups");

    {
        let db = HistoryDatabase::open(&db_path, &backup_dir, None, 5).unwrap();
        db.upsert_progress(Path::new(r"D:\Movies\SavedMovie.mkv"), 512.0, 48.0)
            .unwrap();
        let bak = db.create_backup().expect("backup must succeed");
        assert!(bak.is_file());
        assert!(PathBuf::from(format!("{}.sha256", bak.display())).is_file());
        db.close(false);
    }

    // Corrupt `library.db` on disk and confirm automatic quarantine + backup restoration
    fs::write(&db_path, b"NOT A VALID SQLITE DATABASE HEADER CORRUPTED!!").unwrap();
    assert!(verify_database_integrity(&db_path).is_err());

    let recovered_db = HistoryDatabase::open(&db_path, &backup_dir, None, 5).unwrap();
    let ev = recovered_db.last_recovery_event().unwrap_or_default();
    assert!(
        ev.starts_with("restored:"),
        "expected restored event, got: {ev}"
    );
    let rows = recovered_db.load_all().unwrap();
    assert_eq!(rows.len(), 1);
    assert!((rows[0].pos - 512.0).abs() < 0.01);
}

#[test]
fn test_existing_python_sqlite_database_compatibility() {
    let dir = tempdir().unwrap();
    let py_db_path = dir.path().join("library.db");

    // Create a SQLite database with the exact schema & data format produced by the Python app
    {
        let conn = rusqlite::Connection::open(&py_db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE schema_meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE watch_history (
                norm_path TEXT PRIMARY KEY,
                file_path TEXT NOT NULL,
                pos REAL NOT NULL CHECK(pos >= 0),
                pct REAL NOT NULL CHECK(pct >= 0 AND pct <= 100),
                updated_at REAL NOT NULL
            );
            INSERT INTO schema_meta(key, value) VALUES ('schema_version', '1');
            INSERT INTO watch_history(norm_path, file_path, pos, pct, updated_at)
            VALUES ('h:\\black torch\\tập 01.mp4', 'H:\\Black torch\\Tập 01.mp4', 302.327, 21.28, 1795151504.0);",
        )
        .unwrap();
    }

    verify_database_integrity(&py_db_path).expect("Python library.db schema must pass Rust integrity check");
    let db = HistoryDatabase::open(&py_db_path, dir.path().join("backups"), None, 5).unwrap();
    let rows = db.load_all().unwrap();
    assert_eq!(rows.len(), 1);
    assert!((rows[0].pos - 302.327).abs() < 0.01);
}

#[test]
fn test_playlist_manager_navigation_search_and_mutations() {
    let dir = tempdir().unwrap();
    let a = dir.path().join("Episode 01.mp4");
    let b = dir.path().join("Episode 02.mp4");
    let c = dir.path().join("Special OVA.mkv");
    for f in [&a, &b, &c] {
        fs::write(f, b"\x00\x00\x00\x18ftypmp42").unwrap();
    }

    let mut pl = PlaylistManager::new();
    pl.set_groups(vec![(
        "Season 1".to_string(),
        vec![a.clone(), b.clone(), c.clone()],
    )]);
    assert_eq!(pl.total_in_current_group(), 3);

    pl.select_episode(&a);
    assert_eq!(pl.prev_episode(), None);
    assert_eq!(pl.next_episode(), Some(b.clone()));

    pl.select_episode(&b);
    assert_eq!(pl.prev_episode(), Some(a.clone()));
    assert_eq!(pl.next_episode(), Some(c.clone()));

    pl.set_search_query("ova");
    assert_eq!(pl.filtered_episodes().len(), 1);
    pl.set_search_query("");

    let next_after_remove = pl.remove_video(&b);
    assert_eq!(next_after_remove, Some(c));
    assert_eq!(pl.total_in_current_group(), 2);
}
