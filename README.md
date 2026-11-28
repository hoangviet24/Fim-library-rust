# Fluent Media Player (Rust Edition)

**Your Movies. Your Library. Your Experience — Now Native on Windows in Rust.**

Fluent Media Player (Film Library) is a fast, local-first, security-hardened Windows x64 desktop video library and media player built completely in **Rust** (`eframe`/`egui` + `libVLC` + `SQLite`). It lets you open individual video files or recursively scan entire movie/series folders, navigate episodes effortlessly, preview scenes directly on the seekbar, pop video out into an always-on-top Mini Player, and automatically resume every episode right where you left off.

![Fluent Media Player](assets/image.png)

---

## Technology Stack

| Component | Technology | Role |
|---|---|---|
| **Primary Language** | **Rust** (2021 Edition, Stable Toolchain) | Memory-safe native Windows x64 application logic & UI |
| **Desktop GUI** | **`eframe` / `egui` (`glow` OpenGL)** + **`windows-sys`** | 60 FPS GPU-accelerated Fluent Dark interface, multi-viewport Mini Player, DWM borderless fullscreen,Segoe UI Vietnamese typography |
| **Media Playback & Thumbnails** | **`libVLC` 3.x** (Verified Dynamic Win32 FFI) | Embedded video decoding, subtitle compositing, headless background thumbnail & seekbar preview frame extraction |
| **Database & Persistence** | **`rusqlite` (Bundled SQLite 3 + WAL + Backup API)** | Crash-safe ACID watch history, automatic SHA-256 verified backups, corruption recovery, legacy JSON migration |
| **Native Dialogs & Shell** | **`rfd`** + **Win32 Shell / Registry / Named Pipe APIs** | Native Windows 11 file/folder dialogs, Recycle Bin deletion, Explorer file selection, single-instance IPC, `Open With` integration |
| **Packaging** | **PowerShell** + **Inno Setup 6** + **.NET ZipArchive** | Self-contained Portable ZIP (`FluentMediaPlayer-Portable-x64.zip`) and Windows Setup Wizard (`FluentMediaPlayer-Setup-x64.exe`) |

No Python, Node.js, OpenCV, or external development runtimes are required to run packaged builds.

---

## Features

### 1. Video Library & Playlist Management
- **Open File or Recursive Folder Scan**: Supports `.mp4`, `.mkv`, `.avi`, `.mov`, `.flv`, `.wmv`, `.webm`, `.m4v`, and `.ts`.
- **Smart Folder Grouping**: Automatically groups episodes by their containing subfolders with an instant episode search bar and group selector.
- **Drag & Drop**: Drop any video file or movie folder onto the Landing Page or Player window to start watching immediately.
- **Playlist Operations**: Add extra videos to the active playlist, remove entries from the playlist without deleting files, rename videos safely on disk, move videos to the **Windows Recycle Bin**, reveal files in **Windows Explorer**, and inspect 4-tab **Video Properties** (`General`, `Video`, `Audio`, `Subtitles`).

### 2. Embedded Video Player & Window Modes
- **Full Transport Controls**: Play/Pause, Stop/Release, ±5s quick skip, clickable seek slider with total/remaining time toggle, volume slider (`0–100%`) + mouse wheel control, mute toggle, and flexible playback speed (`0.5x` – `2.0x` via menu, `0.25x` – `4.0x` via `[` / `]`).
- **Auto-Next Episode**: Automatically advances to the next episode in the playlist when playback finishes.
- **True Borderless Fullscreen**: Pixel-exact Windows 11 borderless fullscreen (`DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_DONOTROUND`, `DWMWA_BORDER_COLOR = DWMWA_COLOR_NONE`) with automatic cursor and overlay hiding, restoring exact Normal or Maximized window placement on exit.
- **Floating Mini Player (Picture-in-Picture)**: Always-on-top floating viewport (`520×292`, resizable) with independent transport overlay, wheel volume control, and one-click/double-click restoration.
- **Theater Mode & Focus-Safe Overlays**: Collapsible playlist sidebar (`B`) and strict focus/deactivation detection so overlays immediately hide on `Alt + Tab` and never float over other Windows apps.

### 3. Asynchronous Thumbnails & Seekbar Hover Preview
- **Non-Blocking Playlist Thumbnails**: Extracted asynchronously in a cancellable background worker using a headless `libVLC` pipeline and cached atomically as JPEG files in `thumb_cache/`.
- **YouTube-Style Seekbar Hover Preview**: Displays a `160×90` scene preview and timestamp when hovering over the progress bar, backed by a 300-frame LRU RAM cache (2-second buckets).

### 4. Watch History & Data Compatibility
- **Automatic Resume**: Saves playback position (`pos`) and percentage (`pct`) every 3 seconds during playback and flushes immediately on pause, episode switch, rename, or exit.
- **Recent History**: Displays up to 3 recently watched existing videos on the Landing Page for instant one-click resumption.
- **Seamless Legacy Compatibility**: Reads existing `library.db` databases directly and automatically migrates legacy `video_history.json` files into SQLite on first run (archiving the original to `video_history.json.migrated.bak`).

### 5. Local-First Security Architecture
- **Filesystem Protection**: Blocks path traversal (`..`), Win32 device paths (`\\.\`, `\\?\`), UNC auto-traversal, NTFS Alternate Data Streams (`:`), Windows reserved device names (`CON`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`), and symlink/NTFS junction escapes (`GetFileAttributesW` `FILE_ATTRIBUTE_REPARSE_POINT`).
- **Authorized Scope Enforcement**: Rename and delete operations are restricted strictly to folders and files explicitly opened by the user, releasing media handles cleanly and preferring the Windows Recycle Bin (`SHFileOperationW` `FOF_ALLOWUNDO`).
- **Media & Runtime Hardening**: Rejects disguised executables/scripts (`MZ`, `ELF`, `#!`, HTML/JS) renamed to video extensions, initializes `libVLC` with `--no-metadata-network-access --no-lua`, sanitizes control & BiDi override characters from metadata, redacts `%USERPROFILE%` in logs, verifies DLL containment before `LoadLibraryExW`, and validates SHA-256 `integrity_manifest.json`.

---

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Space` | Play / Pause |
| `Left` / `Right` | Seek backward / forward 5 seconds |
| `Up` / `Down` | Increase / decrease volume by 5% |
| `M` | Mute / Unmute |
| `F` | Toggle Fullscreen |
| Double-click video | Toggle Fullscreen (or restore Mini Player) |
| `Esc` | Exit Fullscreen / Close active dialog |
| `P` / `Ctrl + Left` | Previous video in playlist |
| `N` / `Ctrl + Right` | Next video in playlist |
| `B` | Show / Hide playlist sidebar (Theater Mode) |
| `Ctrl + O` | Open movie folder |
| `O` | Open single video file |
| `[` / `]` | Decrease / increase playback speed by `0.25x` |

Shortcuts are automatically suppressed while typing into the playlist search bar or rename dialog.

---

## Project Architecture

```text
.
├── src/
│   ├── main.rs              # Binary entry point (Windows GUI subsystem in release)
│   ├── lib.rs               # Library crate root for integration tests
│   ├── app/                 # FluentPlayerApp state machine, CLI flags, shortcuts, timers
│   ├── config/              # Portable / Installed / Development mode & path resolution
│   ├── security/            # Path/reparse guard, disguised-media check, SHA-256 manifest, privacy
│   ├── database/            # SQLite WAL engine, ACID tx, integrity_check, backups & JSON migration
│   ├── history/             # Throttled playback progress tracking & recent videos service
│   ├── filesystem/          # Safe directory scanner, Recycle Bin, safe rename, Explorer, IPC, Registry
│   ├── player/              # Verified dynamic libVLC FFI, vmem GPU frame sink, metadata analyzer
│   ├── library/             # Folder grouping & sibling episode discovery
│   ├── playlist/            # Active group/episode state, instant search filter, navigation
│   ├── thumbnail/           # Cancellable async JPEG thumbnail worker & LRU seekbar preview manager
│   ├── ui/                  # Fluent Dark theme, landing, controls, marquee, sidebar, overlays, dialogs
│   └── utils/               # Time/size/bitrate formatters & Windows path normalization
├── assets/                  # Application icons (logo.ico, logo.png, logo-transparent.png) & screenshots
├── vlc/                     # Embedded 64-bit libVLC runtime (libvlc.dll, libvlccore.dll, plugins/)
├── scripts/
│   ├── build.ps1            # Builds release x64 Rust binary
│   ├── package-portable.ps1 # Builds dist/FluentMediaPlayer-Portable-x64.zip
│   ├── package-installer.ps1# Builds dist/FluentMediaPlayer-Setup-x64.exe
│   └── build-all.ps1        # End-to-end build, packaging, and checksum verification
├── installer/
│   └── installer.iss        # Inno Setup 6 Windows x64 installer definition
├── tests/                   # Security, filesystem, SQLite migration, and libVLC integration tests
├── Cargo.toml
├── Cargo.lock
└── MIGRATION_PLAN.md        # Detailed Python-to-Rust architectural decisions
```

---

## Data Storage Locations

Fluent Media Player automatically selects its data directory based on how it is launched:

1. **Portable Mode** (`portable.mode` file present beside `FluentMediaPlayer.exe`):
   - Stores all data locally in `<PortableFolder>\data\`:
     - `data\library.db` — SQLite watch history database
     - `data\thumb_cache\` — Cached `16:9` JPEG thumbnails (`<sha256_24>.jpg`)
     - `data\backups\` — Rolling SHA-256 verified SQLite backups (`library_*.db` + `.sha256`)
   - Does **not** write `HKCU` `Open With` registry keys, leaving zero trace on host PCs.
   - If placed on a read-only medium, displays a clear warning rather than silently losing data.

2. **Installed Mode** (no `portable.mode` beside `FluentMediaPlayer.exe`):
   - Stores all user data under `%APPDATA%\FluentMediaPlayer\` (`C:\Users\<User>\AppData\Roaming\FluentMediaPlayer\`).
   - Never writes user data inside `Program Files`.
   - Preserves watch history across upgrades and reinstalls; during interactive uninstall, asks whether to keep or delete `%APPDATA%\FluentMediaPlayer`.

3. **Development Mode** (`cargo run` from the repository):
   - Uses `<repo>\dev_data\` (seeding non-destructively from any existing root `library.db` or `video_history.json` on first run).

### Helpful CLI Flags
- `FluentMediaPlayer.exe "<path-to-video>"` — Opens and plays a video directly (or forwards it to the running instance).
- `FluentMediaPlayer.exe --register-open-with` — Registers Windows Explorer `Open With` associations under `HKCU` (no Admin required).
- `FluentMediaPlayer.exe --clear-app-data` — Safely removes application-owned history, thumbnails, and backups without touching user video files.
- `FluentMediaPlayer.exe --verify-self` — Verifies runtime SHA-256 manifest, `libVLC` DLL loading, and SQLite health.

---

## Development Setup & Build Instructions

### Prerequisites (For Building from Source)
- **OS**: Windows 10 (1809+) or Windows 11 x64
- **Rust**: Stable toolchain (`x86_64-pc-windows-msvc`) via [rustup.rs](https://rustup.rs)
- **C/C++ Linker**: Visual Studio 2022+ Build Tools (*Desktop development with C++*)
- **libVLC x64 Runtime**: Present in `./vlc` (`libvlc.dll`, `libvlccore.dll`, `plugins/`)
- **Inno Setup 6**: Installed (`ISCC.exe`) for building the Windows Setup `.exe` installer

### Run & Test in Development
```powershell
# Run unit and integration tests
cargo test

# Launch in development mode
cargo run --release
```

### Build Both Release Distribution Packages
Run the automated build orchestrator in PowerShell:
```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build-all.ps1
```

Or run individual stages:
```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build.ps1
powershell -ExecutionPolicy Bypass -File .\scripts\package-portable.ps1
powershell -ExecutionPolicy Bypass -File .\scripts\package-installer.ps1
```

Both release packages are output to `dist/`:
- `dist\FluentMediaPlayer-Portable-x64.zip`
- `dist\FluentMediaPlayer-Setup-x64.exe`

---

## Using the Release Packages

### Portable Edition (`FluentMediaPlayer-Portable-x64.zip`)
1. Extract `FluentMediaPlayer-Portable-x64.zip` to any writable folder or USB drive.
2. Run `FluentMediaPlayer-Portable\FluentMediaPlayer.exe` directly — no installation or administrator rights required.
3. Keep `portable.mode` beside `FluentMediaPlayer.exe` so watch history and thumbnails stay inside `FluentMediaPlayer-Portable\data\`.

### Windows Installer (`FluentMediaPlayer-Setup-x64.exe`)
1. Run `FluentMediaPlayer-Setup-x64.exe` and choose your preferred installation directory, Start Menu shortcut, and optional Desktop icon.
2. Standard-user installation works without Administrator elevation (`%LOCALAPPDATA%\Programs\Fluent Media Player`); elevation is requested only if you select a protected system folder.
3. Right-click any supported video in Windows File Explorer -> **Open with** -> **Fluent Media Player**.

---

## Troubleshooting

- **Video fails to play or shows "libVLC unavailable"**:
  Ensure the `vlc\` folder (`libvlc.dll`, `libvlccore.dll`, and `vlc\plugins\`) sits beside `FluentMediaPlayer.exe` and has not been partially extracted. Run `FluentMediaPlayer.exe --verify-self` to check runtime integrity.
- **Portable mode warns that `data/` is not writable**:
  Do not launch `FluentMediaPlayer.exe` directly from inside an unextracted `.zip` preview or from a write-protected `C:\Program Files` folder while `portable.mode` is present. Extract the folder to your Desktop, Documents, or external drive first.
- **`Video Properties` shows `Metadata extracted via LibVLC` instead of `FFprobe`**:
  This is normal when `ffprobe.exe` is not installed on system `PATH`; the player automatically falls back to its built-in `libVLC` stream parser.

---

## Third-Party Dependencies & Licensing

- **Fluent Media Player Source Code**: MIT License.
- **VideoLAN `libVLC` Runtime (`vlc/`)**: Licensed under the **GNU Lesser General Public License v2.1+ (LGPL-2.1-or-later)**. `FluentMediaPlayer.exe` loads `libvlc.dll` and `libvlccore.dll` dynamically at runtime as unmodified shared libraries; full license notices are included in `vlc/COPYING.txt` and `vlc/AUTHORS.txt`.
- **SQLite (`rusqlite` bundled)**: Public Domain.
- **Rust Ecosystem Crates** (`eframe`, `egui`, `glow`, `winit`, `image`, `rfd`, `serde`, `serde_json`, `sha2`, `chrono`, `thiserror`, `tracing`, `windows-sys`): Licensed under permissive MIT and/or Apache-2.0 licenses.
