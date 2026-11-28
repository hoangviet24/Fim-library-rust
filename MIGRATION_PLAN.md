# Fluent Media Player — Complete Python-to-Rust Migration Plan & Architecture

## 1. Repository Audit Summary

Every module of the existing Python application (`Fluent Media Player v2.0.1`) was audited before writing code:

| Legacy Python Module | Responsibilities & Behaviors Preserved in Rust |
|---|---|
| `app.py` | CLI flags (`--clear-app-data`, `--register-open-with`, `<video_path>`), `SetCurrentProcessExplicitAppUserModelID("FluentMediaPlayer.App.1.0")`, runtime integrity check, single-instance Named Pipe IPC forwarding validated media paths and raising the existing window, HKCU `Open With` registration in installed mode. |
| `config.py` | Runtime mode detection (`Portable` via `portable.mode` beside `.exe`, `Installed` using `%APPDATA%\FluentMediaPlayer`, `Development` using `<repo>/dev_data/`), writable directory verification, `vlc/` containment check & safe DLL loading, supported video extensions (`.mp4`, `.mkv`, `.avi`, `.mov`, `.flv`, `.wmv`, `.webm`, `.m4v`, `.ts`). |
| `main_window.py` | 2-page main stack (`LandingPage` & `PlayerView`), top navigation bar (`Trang chủ`, current folder label, `Đổi thư mục`), embedded video viewport, Pop-out placeholder card, `PlayerControlsBar`, collapsible `PlaylistSidebar` (Theater mode), borderless `Fullscreen` mode preserving Normal/Maximized geometry, Floating Mini Player (`AlwaysOnTop`), 350 ms progress tick, 3 s throttled SQLite history upsert + immediate flush on pause/switch/exit, auto-next episode on `Ended`, drag-and-drop files/folders, Rename/Remove/Delete/Explorer/Properties workflows, focus/deactivation overlay suppression (`Alt+Tab` safety). |
| `player_controller.py` | libVLC wrapper with offline/no-Lua hardening (`--quiet`, `--no-xlib`, `--no-video-title-show`, `--no-metadata-network-access`, `--no-lua`), Play/Pause/Stop/Release (releasing Windows file locks before rename/delete), relative seek (±5 s), percentage seek, volume `0..=100`, mute toggle, playback rate `0.25x..=4.0x`, `HH:MM:SS` / `MM:SS` formatting. |
| `widgets/*` | `LandingPage` (hero drop card + up to 3 recent resumable videos), `PlayerControlsBar` (marquee title, clickable seek slider with remaining-time toggle & hover thumbnail preview popup, 3-cluster transport/volume/speed/view bar), `PlaylistSidebar` (instant search filter, subfolder group selector, `EpisodeItemWidget` with 16:9 thumbnail + status badge + progress bar, right-click context menu), `VideoOverlayPanel` (`main`, `fullscreen`, `popout` auto-hiding after 2.5 s), `FloatingVideoWindow`, `FullscreenVideoWindow` (Win32 DWM borderless), `VideoPropertiesDialog` (header badges + `General`, `Video`, `Audio`, `Subtitles` tabs + `Copy Path` + `Open File Location`). |
| `utils/*` | SQLite history singleton wrapper, async background thumbnail queue (`120x68` / 16:9 JPEG in `thumb_cache/`), async seekbar hover preview extractor (`160x90`, 2 s buckets, LRU RAM cache), metadata analyzer (`ffprobe` primary with safe PATH lookup + libVLC media track parser fallback + external `.srt`/`.ass`/`.ssa`/`.vtt` detection), HKCU `Open With` registrar, Win32 Taskbar icon integration. |
| `security/*` | `validate_path` (blocks control chars, `\\.\`, `\\?\`, UNC, NTFS ADS `:`, `..` traversal, Windows reserved names `CON`/`PRN`/`AUX`/`NUL`/`COM1-9`/`LPT1-9`, trailing dots/spaces), `is_reparse_point_or_symlink` (`GetFileAttributesW` `FILE_ATTRIBUTE_REPARSE_POINT`), `AuthorizedScope`, `safe_walk_videos` (depth/count limits, no symlink traversal, realpath containment), `move_to_recycle_bin` (`SHFileOperationW` `FO_DELETE | FOF_ALLOWUNDO` with sharing-violation retries), `safe_delete_file`, `safe_rename_file`, `open_in_explorer_safely` (`ILCreateFromPathW` + `SHOpenFolderAndSelectItems`), `HistoryDatabase` (WAL + `synchronous=FULL` + `BEGIN IMMEDIATE` + `PRAGMA integrity_check` + SHA-256 backups + automatic corruption quarantine/recovery + one-time `video_history.json` migration), `check_disguised_or_invalid_media` (blocks `MZ`/ELF/shebang/script/HTML disguised files), `sanitize_metadata_text` (strips control & BiDi override chars), `sanitize_for_log` (`%USERPROFILE%` redaction), `verify_runtime_integrity` & `generate_integrity_manifest`. |

---

## 2. GUI & Video Rendering Architecture Evaluation

### 2.1 Desktop GUI Framework Evaluation

| Candidate | Evaluation for Native Windows Media Player | Decision |
|---|---|---|
| **Tauri 2** | Relies on WebView2 (Chromium multi-process engine, ~120–250 MB baseline RAM) and an HTML/JS frontend. Embedding native video via child `HWND` suffers from WebView2 DirectComposition z-order occlusion (HTML overlays cannot blend transparently over a child `HWND`), and requires web frontend assets alongside Rust. | **Rejected** |
| **Slint** | Uses a proprietary `.slint` DSL, restrictive licensing tiers (GPLv3 / Paid / Ambassador), and limited runtime multi-window dynamic surface composition for floating PiP + hover preview popups + custom marquee gradient rendering. | **Rejected** |
| **iced** | Elm-style architecture has higher boilerplate for rapid 350 ms media ticks, multi-viewport PiP windows, custom immediate-mode painters, and dynamic context menus. | **Rejected** |
| **`eframe` / `egui` (`glow` OpenGL backend + `winit` + `windows-sys`)** | Pure Rust, single self-contained native `.exe` (~4–6 MB), low RAM footprint (~25–40 MB idle), native multi-viewport support (`ViewportBuilder` for Floating Mini Player), 60 FPS GPU-accelerated custom rendering (Fluent Dark cards, marquee fade gradients, clickable sliders, hover preview cards, modal dialogs, context menus), direct Win32 `HWND` access via `raw-window-handle`, and crisp Vietnamese typography by loading Windows `Segoe UI` (`segoeui.ttf`) + `Segoe UI Symbol` (`seguisym.ttf`) + `Consolas` (`consola.ttf`). | **Selected** |

### 2.2 Media Playback & Windows HWND Integration Evaluation

Two libVLC integration models were evaluated on Windows x64:

1. **Compile-time `vlc-rs` crate + Child Win32 `HWND` (`libvlc_media_player_set_hwnd`)**:
   - *Build blocker*: VideoLAN's standard Windows runtime (`vlc/libvlc.dll` + `libvlccore.dll`) does not ship MSVC `.lib` import libraries, causing `vlc-rs` link failures on clean MSVC environments.
   - *Airspace / Z-order defect*: In hardware-accelerated single-surface GUIs (`egui`/`winit`), a Win32 `WS_CHILD` `HWND` renders above the parent GPU surface, occluding in-window translucent overlays (`VideoOverlayPanel`), seekbar thumbnail popups, context menus, and modal dialogs (`Rename`, `Delete`, `Video Properties`), and causes black-frame flashes when reparenting across Main, Fullscreen, and Floating Mini Player windows.
2. **Dynamic Verified FFI (`libvlc.dll`) + `vmem` GPU Texture Pipeline (`libvlc_video_set_callbacks`) + Win32 `HWND` Window/DWM Integration (Selected)**:
   - **Safe Dynamic Loading**: `libvlccore.dll` and `libvlc.dll` are verified for path containment and non-symlink status inside `<app>/vlc/` before loading via Win32 `SetDllDirectoryW` + `LoadLibraryExW(..., LOAD_WITH_ALTERED_SEARCH_PATH)`, preventing DLL hijacking and eliminating compile-time SDK `.lib` dependencies.
   - **Direct Embedded Video Rendering**: Frames decoded by `libVLC` (with embedded/external subtitles composited by VLC) are delivered via `libvlc_video_set_callbacks` (`RV32`) into a triple-buffered lock-free/minimal-lock frame slot, uploaded only on frame-generation changes into an `egui::TextureHandle`, and drawn with exact SAR/DAR aspect-ratio letterboxing inside the active viewport (Main Video Area, Borderless Fullscreen, or Floating Mini Player).
   - **Self-Contained Thumbnail & Seekbar Preview Engine**: A dedicated headless `libVLC` worker (`--vout=vmem --aout=dummy --no-audio`) extracts `120x68` playlist thumbnails (saved atomically as JPEG via the pure-Rust `image` crate) and `160x90` seekbar hover previews in background threads—completely eliminating the 90 MB Python OpenCV dependency while supporting every codec in `vlc/plugins/`.
   - **Native Win32 `HWND` Integration**: Extracted via `raw-window-handle` to apply Windows 11 DWM immersive dark mode, DWM borderless fullscreen (`DWMWA_NCRENDERING_POLICY`, `DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_DONOTROUND`, `DWMWA_BORDER_COLOR = DWMWA_COLOR_NONE`, exact `GetMonitorInfoW` `rcMonitor` bounds, `WINDOWPLACEMENT` save/restore), Taskbar `AppUserModelID`, and Win32 `WM_SETICON`.

---

## 3. Target Rust Module Architecture

```text
src/
├── main.rs                 # Entry point, CLI flags, Single-Instance IPC, App launch
├── lib.rs                  # Crate exports for integration tests
├── app/
│   └── mod.rs              # FluentPlayerApp state machine, commands, timers, shortcuts
├── config/
│   └── mod.rs              # Portable / Installed / Dev mode resolution, paths, constants
├── security/
│   ├── mod.rs
│   ├── path_guard.rs       # Path validation, ADS/UNC/traversal/reserved-name/reparse checks, AuthorizedScope
│   ├── media_guard.rs      # Disguised binary check, safe VLC args, safe ffprobe lookup, metadata sanitizer
│   ├── integrity.rs        # Contained file check, SHA-256 runtime manifest generator & verifier, IPC validator
│   └── privacy.rs          # Log %USERPROFILE% redaction, writability probe, clear_application_data
├── database/
│   └── mod.rs              # SQLite WAL HistoryDatabase, ACID transactions, integrity_check, SHA-256 backups & recovery, legacy JSON migration
├── history/
│   └── mod.rs              # Playback history service, throttled upsert, rename/delete sync, recent items
├── filesystem/
│   └── mod.rs              # Safe recursive folder scanner, Recycle Bin delete, safe rename, Explorer select, HKCU Open With, Named Pipe IPC
├── player/
│   ├── mod.rs
│   ├── vlc_ffi.rs          # Verified dynamic Win32 loader & C ABI bindings for libvlc.dll
│   ├── engine.rs           # MediaPlayer controller, vmem frame sink, playback/seek/volume/rate state
│   └── metadata.rs         # Async Video Properties analyzer (FFprobe + libVLC track fallback + external subtitles)
├── library/
│   └── mod.rs              # Folder grouping model, sibling episode discovery, metadata formatting
├── playlist/
│   └── mod.rs              # Active group/episode list, instant search filter, add/remove/rename/next/prev
├── thumbnail/
│   ├── mod.rs
│   ├── worker.rs           # Cancellable async playlist thumbnail generator & disk cache (thumb_cache/)
│   └── preview.rs          # Async seekbar hover frame extractor (2s buckets) & bounded LRU RAM cache
├── ui/
│   ├── mod.rs
│   ├── theme.rs            # Fluent Dark palette,Segoe UI Vietnamese font loader, shared custom widgets
│   ├── marquee.rs          # Smooth horizontal Marquee label with pause & edge fade
│   ├── landing.rs          # Hero drop-zone card & Recent History resume list
│   ├── controls.rs         # Minimalist 3-row PlayerControlsBar & seekbar hover preview popup
│   ├── sidebar.rs          # Collapsible PlaylistSidebar, episode cards, right-click context menu
│   ├── overlay.rs          # Auto-hiding VideoOverlayPanel (Main / Fullscreen / Mini Player) + focus guard
│   ├── floating.rs         # Always-on-top Floating Mini Player viewport & placeholder card
│   ├── fullscreen.rs       # Win32 DWM borderless fullscreen controller & cursor auto-hide
│   └── dialogs.rs          # Fluent Dark Rename, Delete confirmation, Error, and 4-tab Video Properties dialogs
└── utils/
    └── mod.rs              # Time/size/bitrate formatters, Windows path normalization, Win32 window icon helpers
```

---

## 4. Staged Execution Plan

1. **Stage 1**: Complete repository audit & architecture documentation (`MIGRATION_PLAN.md`).
2. **Stage 2**: Initialize Cargo project (`Cargo.toml`, `build.rs`), `config`, `utils`, and module tree on dedicated branch `feat/rust-migration`.
3. **Stage 3**: Implement `security`, `database`, `history`, and `filesystem` (including Named Pipe IPC, Recycle Bin, Explorer Shell API, HKCU `Open With`, and legacy `video_history.json` / `library.db` compatibility).
4. **Stage 4**: Implement `player` (`vlc_ffi`, `engine`, `metadata`) and `thumbnail` (`worker`, `preview`).
5. **Stage 5**: Implement full Fluent Dark `ui` (`theme`, `marquee`, `landing`, `controls`, `sidebar`, `overlay`, `floating`, `fullscreen`, `dialogs`).
6. **Stage 6**: Integrate `app` state machine, drag-and-drop, all keyboard shortcuts, focus-loss overlay hiding, and data migration.
7. **Stage 7**: Write and run comprehensive unit & integration tests (`cargo test`) + live execution checks.
8. **Stage 8**: Create `scripts/build.ps1`, `scripts/package-portable.ps1`, `scripts/package-installer.ps1`, `scripts/build-all.ps1`, and `installer/installer.iss`, producing and verifying `dist/FluentMediaPlayer-Portable-x64.zip` and `dist/FluentMediaPlayer-Setup-x64.exe`.
9. **Stage 9**: Update `README.md` and perform final deliverable & clean-runtime verification.
