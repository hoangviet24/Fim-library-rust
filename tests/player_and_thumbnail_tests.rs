use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use fluent_media_player::filesystem::safe_rename_file;
use fluent_media_player::player::{extract_video_metadata, MediaEngine};
use fluent_media_player::security::AuthorizedScope;
use fluent_media_player::thumbnail::{generate_thumbnail_sync, PreviewManager};
use tempfile::tempdir;

fn create_sample_mp4(dest: &Path) -> bool {
    let status = Command::new("ffmpeg")
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=6:size=640x360:rate=24",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=6",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(dest)
        .output();
    matches!(status, Ok(out) if out.status.success() && dest.is_file())
}

#[test]
fn test_libvlc_playback_thumbnails_preview_metadata_and_file_unlock() {
    let vlc_dir_buf = Path::new(env!("CARGO_MANIFEST_DIR")).join("vlc");
    let vlc_dir = vlc_dir_buf.as_path();
    assert!(
        vlc_dir.join("libvlc.dll").is_file(),
        "Bundled vlc/libvlc.dll must exist at {}",
        vlc_dir.display()
    );

    let dir = tempdir().unwrap();
    let sample_mp4 = dir.path().join("sample_episode.mp4");
    let sample_srt = dir.path().join("sample_episode.vi.srt");
    if !create_sample_mp4(&sample_mp4) {
        return;
    }
    fs::write(
        &sample_srt,
        "1\n00:00:00,500 --> 00:00:03,000\nXin chào Rust!\n",
    )
    .unwrap();

    // 1. Verify Metadata Extraction (Resolution, FPS, Duration, Audio, External VI Subtitle)
    let md = extract_video_metadata(&sample_mp4, vlc_dir);
    assert!(md.exists);
    assert_eq!(md.video.resolution, "640 × 360");
    assert!(!md.audio_streams.is_empty());
    assert!(!md.subtitle_streams.is_empty());
    assert!(md.subtitle_streams[0].language.contains("Vietnamese"));

    // 2. Verify Self-Contained libVLC Async Thumbnail Generation (`thumb_cache/`)
    let cache_dir = dir.path().join("thumb_cache");
    let thumb_path = generate_thumbnail_sync(&sample_mp4, &cache_dir, vlc_dir, None)
        .expect("libVLC thumbnail generation must produce JPEG");
    assert!(thumb_path.is_file());
    assert!(fs::metadata(&thumb_path).unwrap().len() > 500);

    // 3. Verify Seekbar Hover Preview Manager (`160x90`)
    let mut pm = PreviewManager::new(vlc_dir.to_path_buf(), Arc::new(|| {}));
    let _ = pm.get_or_request(&sample_mp4, 2000);
    let t0 = Instant::now();
    let mut got_preview = None;
    while t0.elapsed() < Duration::from_secs(5) {
        if let Some(img) = pm.get_or_request(&sample_mp4, 2000) {
            got_preview = Some(img);
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    let preview_img = got_preview.expect("Seekbar preview frame must be extracted");
    assert_eq!(preview_img.size, [160, 90]);
    pm.stop();

    // 4. Verify Live Playback, Controls, Frame Streaming & Clean File Lock Release
    let mut engine = MediaEngine::new(vlc_dir);
    assert!(engine.is_available(), "err: {:?}", engine.init_error());
    engine.load_media(&sample_mp4).unwrap();
    assert!(engine.play());

    let start = Instant::now();
    let mut last_seq = 0u64;
    let mut decoded_frame = None;
    while start.elapsed() < Duration::from_secs(5) {
        if let Some(snap) = engine.poll_frame(last_seq) {
            last_seq = snap.seq;
            decoded_frame = Some(snap);
            if engine.length_ms() > 0 {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    let snap = decoded_frame.expect("MediaEngine must decode RGBA video frames");
    assert_eq!(snap.width, 640);
    assert_eq!(snap.height, 360);
    assert!(engine.length_ms() >= 5000);

    engine.set_volume(65);
    assert_eq!(engine.volume(), 65);
    assert!(engine.toggle_mute());
    assert!(!engine.toggle_mute());
    engine.set_rate(1.5);
    assert!((engine.rate() - 1.5).abs() < 0.01);
    engine.seek_relative_secs(1.0);
    engine.pause();

    // Release media and immediately rename file on Windows to prove zero lingering file lock!
    engine.release_media();
    let mut scope = AuthorizedScope::new();
    scope.authorize_directory(dir.path()).unwrap();
    let renamed = safe_rename_file(
        &sample_mp4,
        "sample_episode_renamed",
        ".mp4",
        Some(&mut scope),
        false,
        false,
    )
    .expect("File must not remain locked after MediaEngine::release_media()");
    assert!(renamed.is_file());

    // 5. Verify 1920x1080 H.264 playback never shrinks to 1902x1080 or leaks bottom padding lines!
    let hd_mp4 = dir.path().join("hd_1080p.mp4");
    let hd_ok = Command::new("ffmpeg")
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=red:size=1920x1080:duration=2:rate=24",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&hd_mp4)
        .output();
    if matches!(hd_ok, Ok(o) if o.status.success() && hd_mp4.is_file()) {
        engine.load_media(&hd_mp4).unwrap();
        assert!(engine.play());
        let t_hd = Instant::now();
        let mut hd_snap = None;
        let mut seq_hd = last_seq;
        while t_hd.elapsed() < Duration::from_secs(5) {
            if let Some(s) = engine.poll_frame(seq_hd) {
                seq_hd = s.seq;
                if engine.video_dimensions() == Some((1920, 1080)) {
                    hd_snap = Some(s);
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let s1080 = hd_snap.expect("1080p frame must decode");
        assert_eq!(s1080.width, 1920, "1080p width must stay exact 1920 (no left/right border)");
        assert_eq!(s1080.height, 1080, "1080p height must stay exact 1080 (no bottom padding)");
        engine.release_media();
    }
}
