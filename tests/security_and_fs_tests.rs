use std::fs;
use std::path::Path;

use fluent_media_player::config::{AppConfig, ExecutionMode, VALID_VIDEO_EXTENSIONS};
use fluent_media_player::filesystem::{safe_delete_file, safe_rename_file, safe_walk_videos};
use fluent_media_player::security::{
    check_disguised_or_invalid_media, clear_application_data, generate_integrity_manifest,
    get_safe_thumbnail_path, is_path_contained, sanitize_for_log, sanitize_metadata_text,
    validate_ipc_payload, validate_new_filename, validate_path, AuthorizedScope, ErrorCode,
    verify_runtime_integrity,
};
use tempfile::tempdir;

#[test]
fn test_path_validation_blocks_traversal_ads_unc_and_reserved() {
    assert_eq!(
        validate_path(r"D:\Movies\..\Windows\System32\cmd.exe", false)
            .unwrap_err()
            .code,
        ErrorCode::Traversal
    );
    assert_eq!(
        validate_path(r"\\server\share\video.mp4", false)
            .unwrap_err()
            .code,
        ErrorCode::InvalidPath
    );
    assert_eq!(
        validate_path(r"\\.\PhysicalDrive0", false)
            .unwrap_err()
            .code,
        ErrorCode::InvalidPath
    );
    assert_eq!(
        validate_path(r"D:\Movies\episode1.mp4:hidden.exe", false)
            .unwrap_err()
            .code,
        ErrorCode::InvalidPath
    );
    assert_eq!(
        validate_path(r"D:\Movies\CON.mp4", false).unwrap_err().code,
        ErrorCode::ReservedName
    );
    assert_eq!(
        validate_path(r"D:\Movies\badtrailing. \ep.mp4", false)
            .unwrap_err()
            .code,
        ErrorCode::InvalidPath
    );
    assert!(validate_path(r"D:\Movies\Anime\Episode 01 [1080p].mkv", false).is_ok());
}

#[test]
fn test_validate_new_filename_enforces_extension_and_blocks_injection() {
    assert_eq!(
        validate_new_filename("Episode 02", ".mkv").unwrap(),
        "Episode 02.mkv"
    );
    assert_eq!(
        validate_new_filename("Episode 02.MKV", ".mkv").unwrap(),
        "Episode 02.mkv"
    );
    assert_eq!(
        validate_new_filename("../evil", ".mp4").unwrap_err().code,
        ErrorCode::Traversal
    );
    assert_eq!(
        validate_new_filename("NUL", ".mp4").unwrap_err().code,
        ErrorCode::ReservedName
    );
    assert_eq!(
        validate_new_filename("trailspace .mp4", ".mp4")
            .unwrap_err()
            .code,
        ErrorCode::InvalidPath
    );
    assert_eq!(
        validate_new_filename("traildot.", ".mp4")
            .unwrap_err()
            .code,
        ErrorCode::InvalidPath
    );
}

#[test]
fn test_disguised_media_detection_blocks_executables_and_scripts() {
    let dir = tempdir().unwrap();
    let fake_pe = dir.path().join("fake_movie.mp4");
    fs::write(&fake_pe, b"MZ\x90\x00\x03\x00\x00\x00FakeExecutablePayload").unwrap();
    assert!(check_disguised_or_invalid_media(&fake_pe).is_err());

    let fake_html = dir.path().join("fake_web.mkv");
    fs::write(&fake_html, b"  <!DOCTYPE html><html><script>alert(1)</script>").unwrap();
    assert!(check_disguised_or_invalid_media(&fake_html).is_err());

    let empty_vid = dir.path().join("zero.mp4");
    fs::write(&empty_vid, b"").unwrap();
    assert!(check_disguised_or_invalid_media(&empty_vid).is_err());

    let valid_mp4_header = dir.path().join("real_header.mp4");
    fs::write(
        &valid_mp4_header,
        b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom",
    )
    .unwrap();
    assert!(check_disguised_or_invalid_media(&valid_mp4_header).is_ok());
}

#[test]
fn test_metadata_and_log_sanitization() {
    let dirty = "Episode\u{202E}gpj.exe\x07\n  Title";
    let clean = sanitize_metadata_text(dirty, 80, "Unavailable");
    assert!(!clean.contains('\u{202E}'));
    assert!(!clean.contains('\x07'));
    assert_eq!(clean, "Episode gpj.exe Title");

    if let Ok(profile) = std::env::var("USERPROFILE") {
        if profile.len() > 3 {
            let msg = format!(r"Cannot open {}\Videos\secret.mp4", profile);
            let redacted = sanitize_for_log(&msg);
            assert!(redacted.contains("%USERPROFILE%"));
        }
    }
}

#[test]
fn test_authorized_scope_rename_delete_and_walk() {
    let allowed = tempdir().unwrap();
    let outside = tempdir().unwrap();

    let sub = allowed.path().join("Season 1");
    fs::create_dir_all(&sub).unwrap();
    let ep1 = sub.join("ep01.mp4");
    let ep2 = allowed.path().join("movie.mkv");
    let non_vid = allowed.path().join("notes.txt");
    let out_vid = outside.path().join("outside.mp4");

    let header = b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom";
    fs::write(&ep1, header).unwrap();
    fs::write(&ep2, header).unwrap();
    fs::write(&non_vid, b"ignore me").unwrap();
    fs::write(&out_vid, header).unwrap();

    let groups = safe_walk_videos(allowed.path(), VALID_VIDEO_EXTENSIONS, 10, 100).unwrap();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].0, "Tất cả tập phim");
    assert_eq!(groups[1].0, "Season 1");

    let mut scope = AuthorizedScope::new();
    scope.authorize_directory(allowed.path()).unwrap();

    // Blocking rename & delete outside authorized scope
    assert_eq!(
        safe_rename_file(&out_vid, "hacked", ".mp4", Some(&mut scope), false, false)
            .unwrap_err()
            .code,
        ErrorCode::OutsideScope
    );
    assert_eq!(
        safe_delete_file(&out_vid, Some(&scope), false, false)
            .unwrap_err()
            .code,
        ErrorCode::OutsideScope
    );

    // Allowed rename inside authorized scope
    let renamed =
        safe_rename_file(&ep1, "Episode 01 Renamed", ".mp4", Some(&mut scope), false, false)
            .unwrap();
    assert!(renamed.is_file());
    assert!(!ep1.exists());
    assert_eq!(
        renamed.file_name().unwrap().to_str().unwrap(),
        "Episode 01 Renamed.mp4"
    );

    // Safe delete inside authorized scope
    safe_delete_file(&renamed, Some(&scope), false, false).unwrap();
    assert!(!renamed.exists());
}

#[test]
fn test_thumbnail_cache_containment_and_clear_app_data_preserves_user_videos() {
    let data_dir = tempdir().unwrap();
    let cache_dir = data_dir.path().join("thumb_cache");
    let backups_dir = data_dir.path().join("backups");
    fs::create_dir_all(&cache_dir).unwrap();
    fs::create_dir_all(&backups_dir).unwrap();

    let thumb = get_safe_thumbnail_path(Path::new(r"D:\Anime\Ep 01.mp4"), &cache_dir).unwrap();
    assert!(is_path_contained(&thumb, &cache_dir));
    assert!(thumb.to_string_lossy().ends_with(".jpg"));

    fs::write(data_dir.path().join("library.db"), b"sqlite").unwrap();
    fs::write(cache_dir.join("abc.jpg"), b"jpg").unwrap();
    fs::write(backups_dir.join("library_bak.db"), b"bak").unwrap();
    let user_video = data_dir.path().join("precious_family_video.mp4");
    fs::write(&user_video, b"\x00\x00\x00\x18ftypmp42").unwrap();

    let report = clear_application_data(data_dir.path(), true);
    assert!(report.errors.is_empty());
    assert!(!data_dir.path().join("library.db").exists());
    assert!(!cache_dir.exists());
    assert!(!backups_dir.exists());
    // User video MUST remain completely untouched!
    assert!(user_video.is_file());

    // IPC payload validation
    let valid_ipc = validate_ipc_payload(
        user_video.to_string_lossy().as_bytes(),
        VALID_VIDEO_EXTENSIONS,
        4096,
    );
    assert!(valid_ipc.is_some());
    assert!(validate_ipc_payload(b"..\\..\\cmd.exe", VALID_VIDEO_EXTENSIONS, 4096).is_none());
}

#[test]
fn test_integrity_manifest_and_portable_vs_installed_config() {
    let dist = tempdir().unwrap();
    fs::create_dir_all(dist.path().join("vlc")).unwrap();
    fs::create_dir_all(dist.path().join("assets")).unwrap();
    fs::write(dist.path().join("FluentMediaPlayer.exe"), b"binary").unwrap();
    fs::write(dist.path().join("vlc").join("libvlc.dll"), b"dll1").unwrap();
    fs::write(dist.path().join("vlc").join("libvlccore.dll"), b"dll2").unwrap();
    fs::write(dist.path().join("assets").join("logo.ico"), b"icon").unwrap();

    let manifest_path = dist.path().join("integrity_manifest.json");
    generate_integrity_manifest(dist.path(), &manifest_path).unwrap();

    let ok_rep = verify_runtime_integrity(dist.path());
    assert!(ok_rep.ok, "warnings: {:?}", ok_rep.warnings);

    // Tamper with a core DLL and confirm integrity check detects SHA-256 mismatch
    fs::write(dist.path().join("vlc").join("libvlc.dll"), b"tampered!").unwrap();
    let bad_rep = verify_runtime_integrity(dist.path());
    assert!(!bad_rep.ok);

    let cfg = AppConfig::for_paths(
        ExecutionMode::Portable,
        dist.path().to_path_buf(),
        dist.path().join("data"),
    );
    assert!(cfg.is_portable());
    assert!(cfg.thumb_cache_dir.is_dir());
    assert!(cfg.backup_dir.is_dir());
}
