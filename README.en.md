<div align="center">

# Fluent Media Player `v3.5.1`

**A fast, local-first, minimalist Windows x64 media library & video player — built 100% in Rust.**

🇻🇳 [Tiếng Việt](README.md) | 🇬🇧 **English**

[![Version](https://img.shields.io/badge/Version-3.5.1-0078D4?style=flat-square)](https://github.com/hoangviet24/Fim-library-rust/releases)
[![Rust](https://img.shields.io/badge/Rust-2021%20Edition-DEA584?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D4?style=flat-square&logo=windows)](https://github.com/hoangviet24/Fim-library-rust/releases)
[![License](https://img.shields.io/badge/License-MIT-107C41?style=flat-square)](LICENSE)

</div>

---

**Fluent Media Player (Film Library)** is a zero-server, zero-telemetry, local-first desktop media library and video player written natively in **Rust** (`eframe`/`egui` + `libVLC` + `SQLite`). Designed with a minimalist **Fluent Dark** aesthetic for Windows 10/11, it launches in under 0.5 seconds, automatically groups multi-season series offline, watches your folders in real time, supports embedded & external subtitles, audio tracks, chapter markers, and resumes every episode right where you left off.

![Fluent Media Player](assets/image.png)

---

## Key Features (`v3.5.1`)

### 1. Local-First Smart Film Library (100% Offline)
- **Offline Series & Season Grouping:** Automatically parses folder hierarchies (`Show\SS1`, `Season 2`, `OVA`) and episodic filenames (`S01E05`, `EP12`, `Tập 24`, `Phần 2`) into clean **Series Cards** with an inline **Series Detail View** (season tabs + one-click Resume). Standalone movies remain individual cards, and grouping can be toggled anytime.
- **Favorites Collection:** Mark favorite movies & episodes from the context menu, highlighted with a subtle golden badge and accessible via the dedicated **`Favorites`** filter tab (persisted in SQLite).
- **85% Cinematic Hero Slideshow:** Smooth crossfade + subtle Ken Burns motion with zero-banding GPU vertex-colored `egui::Mesh` gradients and rich metadata badges (format, file size, resolution, duration).
- **Native Windows Folder Watcher:** Zero-dependency Win32 recursive watcher (`FindFirstChangeNotificationW`) with 650ms debounce — newly downloaded, renamed, or deleted videos appear in your library automatically.
- **Instant Search & Advanced Filter Popover:** Filter by watch status (`All`, `Favorites`, `Watching`, `Unwatched`, `Watched`), sort by Name, Size, Duration, Date Added, Last Modified, or Recently Watched, refine via the compact **Advanced Filter Popover** (format, resolution, file size), and switch seamlessly between **Grid** and **List** views.
- **Safe Local File Management:** Rename on disk, hide from library without deleting, send to the **Windows Recycle Bin**, reveal in **Windows Explorer**, and inspect 4-tab **Video Properties** (`General`, `Video`, `Audio`, `Subtitles`).

### 2. Cinema-Grade Video Player
- **Windows Display Keep-Awake:** Automatically prevents Windows screen-off and idle sleep (`SetThreadExecutionState`) during active video playback, and restores normal power management when paused or closed.
- **Smooth OSD Toast Feedback:** Top-center translucent feedback pill for volume, mute, playback speed, subtitle delay, seeking, Fit/Fill aspect mode, loop toggle, subtitle switching, and screenshots.
- **Refined Cinema Controls:**
  - **Single-click video** to Play/Pause, **Double-click** for Fullscreen, scroll wheel to adjust volume.
  - **Clean Native-Res Screenshots (`F12`):** Saves crisp HUD-free PNG frames directly to the `screenshots\` folder inside the app directory.
  - **Aspect Fit / Fill Toggle (`C`):** Instantly switch between letterboxed `Fit` and edge-to-edge `Fill` (great for 21:9 ultrawide displays).
  - **Single-Episode Loop (`R`), Quick Seek `J`/`L` (`±10s`), and Numeric Seek `0–9` (`0%–90%`).**
- **Full Subtitle & Audio Track Control:**
  - Cycle embedded subtitle tracks with **`S`** or directly from the control bar / Fullscreen HUD.
  - Load external subtitles (`.srt`, `.ass`, `.ssa`, `.vtt`, `.sub`) via file picker or **drag-and-drop directly onto the video**.
  - Adjust **subtitle sync delay (`±100ms`)** from the popover or with `G` / `H` shortcuts.
- **Smart Skip Opening / Ending & Post-Credits-Safe Next Episode Card:**
  - Detects Openings (including mid-episode cold opens) and Endings 100% offline via **Container Chapters** (0ms) and **2-thread parallel Cross-Episode Audio Fingerprinting** (100x real-time speed), cached in SQLite with quiet next-episode pre-scanning.
  - Preserves **Post-Credits / Preview scenes** (`>= 15s` remaining after Ending) by showing **`Skip Ending`** (jumps to the post-credits scene) alongside **`Next Episode`**, and shows a sleek thumbnail **Next Episode Card** at the end of the episode.
- **Chapter Markers & YouTube-Style Seekbar Preview:**
  - Reads container chapters (e.g. *Opening / Main / Ending*), draws clean chapter notches on both Windowed & Fullscreen seekbars, and displays the **chapter title + `168×94` scene preview** on hover.
- **Dual Fullscreen Modes:**
  - **Video Fullscreen (`F` / Double-click):** Pixel-exact Windows 11 borderless cinema (`DWMWCP_DONOTROUND`) with full-parity auto-hiding HUD (Speed, Subtitle, Loop, Screenshot, Chapter ticks).
  - **Player Fullscreen (`Shift + F`):** Borderless full-screen window while keeping the **Episode Playlist** and full controls accessible.
- **Adaptive Playlist Sidebar:**
  - Resizable (`248px – 420px`) with **Comfortable** and **Compact** display modes, automatic header overflow dropdown when narrow, and **smooth 10-second idle auto-compact** during playback (re-expands immediately on hover).
- **Floating Mini Player (PiP) & Hardware Media Keys:** Always-on-top resizable Mini Player viewport plus native support for keyboard & Bluetooth headphone media keys (`Play/Pause`, `Next`, `Prev`, `Stop`).

### 3. Settings Center, Automatic Cleanup & Built-In Updater
- **Settings, Storage & Shortcuts Modal (`F1` or Left Rail):** Inspect live local cache size, toggle automatic OP/ED detection, trigger one-click **`Clean Up Now`** / **`Clear OP/ED Cache`**, and browse the complete keyboard shortcuts cheat sheet.
- **Background Local Housekeeper:** Quietly sweeps stale temp WAVs, orphaned/expired thumbnails (`60 days` / `150 MB` LRU cap), and expired OP/ED cache entries (`90 days`).
- **Zero-Allocation Ping-Pong Double Buffering:** Reuses decoded RGBA frame buffers across frames for cooler CPU usage and smoother long-session playback.
- **Live Black-Thumbnail Self-Healing:** Automatically rejects black/uniform frames during background extraction and opportunistically captures crisp live frames during playback to heal stubborn black thumbnails at zero cost.
- **Full Multilingual Typography:** Loads Windows system fallback fonts (`Segoe UI`, `Yu Gothic / Meiryo`, `Malgun Gothic`, `Microsoft YaHei`, `Segoe UI Emoji`) so Vietnamese, Japanese, Korean, Chinese, and full-width anime titles render cleanly without `□` tofu boxes.
- **Persistent SQLite Storage:** Crash-safe WAL SQLite database storing watch history, favorites, user preferences (`app_settings`), library folders, and SHA-256 verified rolling backups.
- **One-Click GitHub Releases Updater:** Native WinHTTP TLS 1.3 updater supporting both **Installed** and **Portable** modes.

---

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Space` / Click video | Play / Pause |
| `Left` / `Right` | Seek backward / forward 5 seconds |
| `J` / `L` | Seek backward / forward 10 seconds |
| `0` – `9` | Jump to `0%` – `90%` of video |
| `Up` / `Down` / Mouse wheel over video | Volume ±5% |
| `M` | Mute / Unmute |
| `F` / `F11` / Double-click video | Video Fullscreen (pure cinema) |
| `Shift + F` | Player Fullscreen (keeps Playlist & Controls) |
| `Esc` | Exit Fullscreen / Close popup or dialog |
| `P` / `Ctrl + Left` | Previous episode |
| `N` / `Ctrl + Right` | Next episode |
| `B` | Toggle Playlist Sidebar |
| `[` / `]` | Playback speed ±0.25x (`0.25x` – `4.0x`) |
| `S` | Cycle subtitle track |
| `G` / `H` | Subtitle delay `-100ms` / `+100ms` |
| `C` | Toggle aspect mode (`Fit` / `Fill`) |
| `R` | Toggle single-episode loop |
| `F12` | Capture clean PNG screenshot |
| `F1` | Open Settings & Shortcuts modal |
| `Ctrl + O` | Add movie folder |
| `O` | Open single video file |

---

## Download & Installation

Grab the latest x64 release from **[GitHub Releases](https://github.com/hoangviet24/Fim-library-rust/releases)**:

1. **Windows Installer (`FluentMediaPlayer-Setup-x64.exe` — ~45 MB):** Standard per-user/system setup with Windows `Open With` registration; stores data under `%APPDATA%\FluentMediaPlayer\`.
2. **Portable Edition (`FluentMediaPlayer-Portable-x64.zip` — ~50 MB):** Extract and run `FluentMediaPlayer.exe` with zero registry writes; stores all data inside `./data/`.

---

## Building from Source

### Prerequisites
- **Windows 10 (1809+) or Windows 11 x64**
- **Rust Stable** (`x86_64-pc-windows-msvc`) via [rustup.rs](https://rustup.rs)
- **Visual Studio 2022 Build Tools** (*Desktop development with C++*)
- Embedded 64-bit **`vlc/`** runtime (`libvlc.dll`, `libvlccore.dll`, `plugins/`) at the repo root
- **Inno Setup 6** (`ISCC.exe`) for building the Windows Setup installer

```powershell
# Run in development mode
cargo run

# Run the full test suite (22 tests: unit, SQLite, security, live libVLC)
cargo test --lib --tests

# Build optimized release binary
.\scripts\build.ps1

# Build & package Portable ZIP + Windows Installer + SHA-256 verification
.\scripts\build-all.ps1
```

---

## License

Licensed under the **MIT License**. UI icons by [Heroicons](https://heroicons.com) (MIT); media decoding powered by [libVLC](https://www.videolan.org/vlc/libvlc.html) (LGPL).
