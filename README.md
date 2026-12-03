<div align="center">

# Fluent Media Player `v3.5.1`

**Thư viện phim cục bộ & Trình phát video chuẩn Windows x64 — Viết hoàn toàn bằng Rust.**

🇻🇳 **Tiếng Việt** | 🇬🇧 [English](README.en.md)

[![Version](https://img.shields.io/badge/Phiên%20bản-3.5.1-0078D4?style=flat-square)](https://github.com/hoangviet24/Fim-library-rust/releases)
[![Rust](https://img.shields.io/badge/Rust-2021%20Edition-DEA584?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Nền%20tảng-Windows%2010%2F11%20x64-0078D4?style=flat-square&logo=windows)](https://github.com/hoangviet24/Fim-library-rust/releases)
[![License](https://img.shields.io/badge/Giấy%20phép-MIT-107C41?style=flat-square)](LICENSE)

</div>

---

**Fluent Media Player (Film Library)** là ứng dụng quản lý thư viện phim và trình phát video **100% cục bộ (Local-First)**, siêu nhẹ, không cần cài server, không phụ thuộc Internet. Được xây dựng hoàn toàn bằng **Rust** (`eframe`/`egui` + `libVLC` + `SQLite`), ứng dụng mang lại trải nghiệm điện ảnh tối giản theo ngôn ngữ **Fluent Dark** trên Windows 10/11: mở lên dưới 0.5 giây, tự động gom bộ phim theo mùa/tập, theo dõi thư mục thời gian thực, hỗ trợ đầy đủ phụ đề/kênh âm thanh/chapter và tự lưu lịch sử xem chính xác từng giây.

![Fluent Media Player](assets/image.png)

---

## Tính năng nổi bật (`v3.5.1`)

### 1. Thư viện phim thông minh (100% Offline)
- **Tự động gom Bộ phim (Series / Season Grouping):** Tự nhận diện cấu trúc thư mục mùa (`Frieren\SS1`, `Season 2`, `OVA`…) và tên tập (`Tập 24`, `Phần 2 - Tập 38`, `S01E05`, `EP12`…) để gom gọn thành **Thẻ Bộ phim** kèm trang **Chi tiết bộ phim** có lọc theo mùa và nút `Tiếp tục xem`. Phim lẻ vẫn hiển thị độc lập; có thể bật/tắt nhanh chế độ `Gom theo bộ`.
- **Danh sách Yêu thích (Favorites):** Gắn sao các bộ phim tâm đắc qua menu chuột phải, hiển thị huy hiệu nổi bật trên thẻ và lọc tức thì tại tab **`Yêu thích`** (lưu bền vững trong SQLite).
- **Hero Slideshow 85% điện ảnh:** Banner nổi bật với chuyển cảnh crossfade + Ken Burns mượt mà, gradient nội suy GPU (`egui::Mesh` không vệt bậc thang), hiển thị đầy đủ định dạng, dung lượng, độ phân giải và thời lượng.
- **Tự động theo dõi thư mục (Windows Native Folder Watcher):** Tự động phát hiện khi bạn tải thêm tập mới, đổi tên hoặc xóa video trong các thư mục nguồn và cập nhật thư viện tức thì mà không cần bấm "Quét lại".
- **Tìm kiếm & Bộ lọc nâng cao:** Tìm kiếm tức thì, lọc trạng thái (`Tất cả`, `Yêu thích`, `Đang xem`, `Chưa xem`, `Đã xem`), sắp xếp đa tiêu chí (`Tên A–Z`, `Dung lượng`, `Thời lượng`, `Ngày thêm`, `Ngày sửa đổi`, `Xem gần đây`), **Popover Bộ lọc nâng cao** (Định dạng, Độ phân giải, Dung lượng) và chuyển đổi linh hoạt **Lưới (Grid) / Danh sách (List)**.
- **Quản lý tệp an toàn:** Đổi tên trực tiếp, bỏ khỏi danh sách (không xóa file), đưa vào **Thùng rác Windows**, mở vị trí tệp trong **Explorer** và xem **Thuộc tính video 4 tab** (`Chung`, `Video`, `Âm thanh`, `Phụ đề`).

### 2. Trình phát video & Trải nghiệm xem phim
- **Giữ màn hình luôn sáng (Windows Keep-Awake):** Tự động ngăn Windows tắt màn hình hoặc vào chế độ ngủ (`SetThreadExecutionState`) khi đang phát phim, và tự trả lại trạng thái tiết kiệm pin khi tạm dừng hoặc thoát.
- **Phản hồi trực quan OSD Toast:** Hiển thị pill bán trong suốt mượt mà phía trên màn hình mỗi khi chỉnh âm lượng, tốc độ, độ trễ phụ đề, tua nhanh, chuyển khung hình (`Fit`/`Fill`), lặp tập hoặc chụp ảnh.
- **Trải nghiệm điều khiển chuẩn rạp chiếu:**
  - **Click trực tiếp vào video** để Phát/Tạm dừng, **Đúp chuột** để Toàn màn hình, cuộn chuột để chỉnh âm lượng.
  - **Chụp ảnh khung hình sạch (`F12`):** Lưu trực tiếp frame gốc độ phân giải chuẩn (không dính HUD) dạng PNG vào thư mục `screenshots\` ngay trong thư mục ứng dụng.
  - **Chuyển tỷ lệ khung hình (`C`):** Chuyển nhanh giữa `Vừa khung (Fit)` và `Lấp đầy màn hình (Fill)` (phù hợp màn hình ultrawide 21:9).
  - **Lặp lại tập hiện tại (`R`), Tua nhanh `J`/`L` (`±10s`) và phím số `0–9` (`0%–90%`).**
- **Phụ đề & Kênh âm thanh toàn diện:**
  - Chuyển nhanh phụ đề nhúng (`.mkv`) bằng phím **`S`** hoặc nút trên thanh điều khiển (kể cả trong chế độ Toàn màn hình).
  - Nạp tệp phụ đề ngoài (`.srt`, `.ass`, `.ssa`, `.vtt`, `.sub`) qua nút `+ Tải tệp...` hoặc **kéo thả thẳng file phụ đề vào cửa sổ video**.
  - Chỉnh **độ trễ phụ đề (`±100ms`)** bằng popup hoặc phím tắt `G` / `H`.
- **Bỏ qua Mở đầu / Kết thúc thông minh & Thẻ "Tập tiếp theo" giữ Post-Credits:**
  - Tự nhận diện đoạn Opening (kể cả khi xuất hiện giữa tập) và Ending 100% Offline bằng 2 tầng: đọc tức thì từ **Chapter Markers** `.mkv` và **so chéo dấu vân tay âm thanh song song 2 luồng** (`100x` tốc độ thực) giữa các tập cùng mùa, lưu cache vào SQLite và tự quét ngầm tập kế tiếp.
  - Tự phân biệt tập có **cảnh hậu truyện (Post-Credits / Preview)** sau Ending: hiện nút **`Bỏ qua Kết thúc`** để nhảy tới cảnh hậu truyện thay vì cắt ngang, và hiện thẻ **`Tập tiếp theo`** kèm ảnh thu nhỏ ở cuối phim.
- **Chapter Markers & Xem trước cảnh kiểu YouTube:**
  - Tự đọc mốc chương (*Opening / Nội dung / Ending*) trong `.mkv`, vẽ vạch chia trên thanh tua (cả cửa sổ lẫn Toàn màn hình) và hiển thị **tên chương + ảnh xem trước `168×94`** khi rê chuột lên thanh trượt.
- **2 chế độ Toàn màn hình tách biệt:**
  - **Video Fullscreen (`F` / Đúp chuột):** Tràn viền chuẩn Windows 11 (`DWMWCP_DONOTROUND`) với HUD mờ mượt đầy đủ nút Tốc độ, Phụ đề, Lặp tập, Chụp ảnh và vạch Chapter, tự ẩn sau 2.5s.
  - **Player Fullscreen (`Shift + F`):** Toàn màn hình không viền nhưng vẫn giữ nguyên **Danh sách tập** và đầy đủ thanh điều khiển.
- **Danh sách tập (Sidebar) thông minh:**
  - Kéo giãn độ rộng linh hoạt (`248px – 420px`), hỗ trợ **2 chế độ hiển thị** (`Đầy đủ` / `Gọn`), tự động gom nút vào Dropdown khi hẹp.
  - **Tự thu gọn mượt sau 10 giây không tương tác** để nhường tối đa không gian cho khung phim; rê chuột lại là tự bung về kích thước ban đầu.
- **Floating Mini Player (Picture-in-Picture):** Cửa sổ video thu nhỏ luôn nổi trên cùng, hỗ trợ chỉnh âm lượng bằng con lăn chuột.
- **Phím Media phần cứng:** Hỗ trợ nút `Play/Pause`, `Next`, `Previous`, `Stop` từ bàn phím và tai nghe Bluetooth.

### 3. Trung tâm Cài đặt, Dọn rác tự động & Cập nhật trực tiếp
- **Hộp thoại Cài đặt & Phím tắt (`F1` hoặc thanh điều hướng trái):** Xem dung lượng bộ nhớ đệm cục bộ, bật/tắt tự động nhận diện OP/ED, bấm **`Dọn rác ngay`** / **`Xóa cache OP/ED`** 1 chạm và tra cứu đầy đủ bảng phím tắt.
- **Đội ngũ Dọn rác nền tự động (Background Housekeeper):** Chạy ngầm sau khi mở app để dọn tệp tạm WAV, ảnh thu nhỏ mồ côi hoặc quá hạn (`60 ngày` / giới hạn `150 MB` LRU) và dữ liệu OP/ED quá `90 ngày`.
- **Tự chữa lành Thumbnail đen (Zero-Cost Self-Heal):** Bộ lọc chất lượng khung hình tự loại bỏ khung hình đen/đơn sắc, đồng thời tự chụp lại khung hình sắc nét ngay khi phát nếu thumbnail cũ bị đen.
- **Ping-Pong Double Buffering:** Tái sử dụng trực tiếp bộ đệm khung hình (0 cấp phát RAM thừa mỗi frame), giữ CPU mát và mượt.
- **Hiển thị đầy đủ Font đa ngôn ngữ:** Tự nạp font fallback hệ thống Windows (`Segoe UI`, `Yu Gothic / Meiryo`, `Malgun Gothic`, `Microsoft YaHei`, `Segoe UI Emoji`), hiển thị sạch tiếng Việt, Nhật, Hàn, Trung không còn ô vuông `□`.
- **Lưu bền vững vào SQLite:** Tự nhớ tiến độ xem từng tập, danh sách yêu thích, âm lượng, độ rộng/chế độ sidebar, kiểu xem và bộ lọc thư viện; tự động sao lưu định kỳ có kiểm tra `SHA-256`.
- **Kiểm tra & Cập nhật 1 chạm từ GitHub Releases:** Dùng WinHTTP TLS 1.3 native, hỗ trợ nâng cấp trực tiếp cho cả bản **Installer** lẫn **Portable** mà không cần tải thủ công.

---

## Phím tắt

| Phím tắt | Chức năng |
| :--- | :--- |
| `Space` / Click video | Phát / Tạm dừng |
| `←` / `→` | Tua lùi / Tua tiến 5 giây |
| `J` / `L` | Tua lùi / Tua tiến 10 giây |
| `0` – `9` | Nhảy nhanh tới `0%` – `90%` thời lượng phim |
| `↑` / `↓` / Cuộn chuột trên video | Tăng / Giảm âm lượng 5% |
| `M` | Tắt / Bật tiếng |
| `F` / `F11` / Đúp chuột video | Toàn màn hình Video (ẩn giao diện) |
| `Shift + F` | Toàn màn hình Trình phát (giữ Danh sách tập) |
| `Esc` | Thoát Toàn màn hình / Đóng hộp thoại |
| `P` / `Ctrl + ←` | Tập trước |
| `N` / `Ctrl + →` | Tập tiếp theo |
| `B` | Ẩn / Hiện Danh sách tập |
| `[` / `]` | Giảm / Tăng tốc độ phát (`0.25x` – `4.0x`) |
| `S` | Chuyển nhanh kênh phụ đề |
| `G` / `H` | Giảm / Tăng độ trễ phụ đề (`-100ms` / `+100ms`) |
| `C` | Chuyển tỷ lệ khung hình (`Vừa khung` / `Lấp đầy`) |
| `R` | Bật / Tắt Lặp lại tập hiện tại |
| `F12` | Chụp ảnh khung hình sạch (PNG) |
| `F1` | Mở hộp thoại Cài đặt & Phím tắt |
| `Ctrl + O` | Thêm thư mục phim |
| `O` | Mở tệp video lẻ |

*(Phím tắt tự động tạm khóa khi bạn đang nhập chữ vào ô tìm kiếm hoặc hộp thoại đổi tên.)*

---

## Công nghệ & Kiến trúc

| Thành phần | Công nghệ | Vai trò |
| :--- | :--- | :--- |
| **Ngôn ngữ lõi** | **Rust** (2021 Edition) | Hiệu năng native Windows x64, an toàn bộ nhớ |
| **Giao diện Desktop** | **`eframe` / `egui` (`glow`)** + **`windows-sys`** | Giao diện Fluent Dark 60 FPS, gradient GPU `Mesh`, DWM borderless fullscreen, Heroicons SVG |
| **Giải mã & Thumbnail** | **`libVLC` 3.x** (Dynamic Win32 FFI) | Phát đa định dạng, phụ đề, audio tracks, chapters, double-buffer RGBA |
| **Cơ sở dữ liệu** | **`rusqlite` (SQLite 3 + WAL + Backup API)** | Lịch sử xem, cài đặt người dùng, thư mục thư viện, sao lưu kiểm tra SHA-256 |
| **Hệ thống Windows** | **`rfd`** + **Win32 APIs** (WinHTTP, Shell, Pipes) | Theo dõi thư mục native, Thùng rác, Single-instance IPC, phím Media, tự cập nhật GitHub |
| **Đóng gói** | **PowerShell** + **Inno Setup 6** | Bản Portable ZIP (`~50 MB`) và Bộ cài Windows Setup (`~45 MB`) |

```text
src/
├── app/                 # Bộ điều phối ứng dụng, phím tắt, cài đặt (settings.rs), helpers
├── config/              # Nhận diện chế độ Portable / Installed / Dev & đường dẫn dữ liệu
├── database/            # SQLite WAL, ACID, tự khôi phục backup SHA-256, app_settings
├── filesystem/          # Quét thư mục an toàn, FolderWatcher Win32, Thùng rác, IPC, Registry
├── history/             # Theo dõi tiến độ xem & đồng bộ SQLite
├── library/             # Quét nhóm thư mục & bộ phân tích Series/Season offline (series.rs)
├── player/              # Dynamic libVLC FFI, double-buffer engine, phụ đề/audio/chapter, metadata
├── playlist/            # Trạng thái danh sách tập, tìm kiếm tức thì, điều hướng
├── security/            # Chống path traversal, reparse point, kiểm tra chữ ký file & SHA-256 manifest
├── thumbnail/           # Worker trích xuất thumbnail nền, lọc khung hình đen & LRU seekbar preview
├── ui/
│   ├── landing/         # Trang chủ thư viện (mod.rs, hero.rs, cards.rs, modals.rs)
│   ├── controls.rs      # Thanh điều khiển, popup tốc độ, popup Phụ đề & Âm thanh, preview seekbar
│   ├── sidebar.rs       # Danh sách tập (Đầy đủ/Gọn, dropdown hẹp, tự thu gọn sau 10s)
│   ├── overlay.rs       # HUD video tự ẩn mượt mà
│   ├── fullscreen.rs    # Win32 borderless fullscreen chuẩn từng pixel
│   ├── floating.rs      # Cửa sổ Mini Player nổi
│   ├── dialogs.rs       # Hộp thoại Đổi tên, Xóa an toàn, Thuộc tính video 4 tab
│   ├── icons.rs         # Bộ icon Heroicons SVG nhúng sẵn
│   └── theme.rs         # Hệ thống màu Fluent Dark, font fallback CJK, GPU Mesh gradient
└── updater/             # Trình kiểm tra & tải cập nhật GitHub Releases qua WinHTTP
```

---

## Tải về & Cài đặt

Tải trực tiếp phiên bản mới nhất tại **[GitHub Releases](https://github.com/hoangviet24/Fim-library-rust/releases)**:

1. **Bản Cài đặt (`FluentMediaPlayer-Setup-x64.exe` — ~45 MB):**
   - Cài đặt chuẩn Windows, tự đăng ký menu `Open With` cho các định dạng video, lưu dữ liệu tại `%APPDATA%\FluentMediaPlayer\`.
2. **Bản Di động (`FluentMediaPlayer-Portable-x64.zip` — ~50 MB):**
   - Giải nén và chạy ngay `FluentMediaPlayer.exe`, không ghi Registry, toàn bộ lịch sử & thumbnail nằm gọn trong thư mục `data/` đi kèm.

---

## Hướng dẫn Build từ mã nguồn

### Yêu cầu
- **Windows 10 (1809+) / Windows 11 x64**
- **Rust Stable** (`x86_64-pc-windows-msvc`) cài qua [rustup.rs](https://rustup.rs)
- **Visual Studio 2022 Build Tools** (*Desktop development with C++*)
- Thư mục runtime **`vlc/`** (`libvlc.dll`, `libvlccore.dll`, `plugins/`) đặt ở thư mục gốc dự án
- **Inno Setup 6** (`ISCC.exe`) nếu muốn đóng gói bộ cài `.exe`

### Lệnh thường dùng

```powershell
# Chạy thử bản phát triển
cargo run

# Chạy toàn bộ bộ kiểm thử (22 bài test: Unit, SQLite, Bảo mật, libVLC live)
cargo test --lib --tests

# Build bản phát hành --release
.\scripts\build.ps1

# Build & đóng gói trọn bộ (Portable ZIP + Windows Installer + kiểm tra SHA-256)
.\scripts\build-all.ps1
```

### Tham số dòng lệnh hữu ích (CLI)
- `FluentMediaPlayer.exe "<đường-dẫn-video>"` — Mở và phát ngay tệp video (tự chuyển tiếp nếu app đang chạy).
- `FluentMediaPlayer.exe --register-open-with` — Đăng ký `Open With` trên Windows Explorer (không cần quyền Admin).
- `FluentMediaPlayer.exe --clear-app-data` — Xóa sạch lịch sử, cache thumbnail và backup mà không đụng vào video của bạn.
- `FluentMediaPlayer.exe --verify-self` — Tự kiểm tra tính toàn vẹn SHA-256, nạp `libVLC` và cơ sở dữ liệu SQLite.

---

## Giấy phép

Phát hành theo giấy phép **MIT**. Bộ icon sử dụng [Heroicons](https://heroicons.com) (MIT License) và lõi giải mã [libVLC](https://www.videolan.org/vlc/libvlc.html) (LGPL).
