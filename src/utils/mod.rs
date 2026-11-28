use std::path::{Component, Path, PathBuf};

/// Strip Windows extended-length verbatim prefixes (`\\?\UNC\` or `\\?\`)
/// so paths stay compatible with standard Win32/libVLC APIs and legacy Python SQLite keys.
pub fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

/// Lexically normalize an absolute path without resolving symlinks (matching Python `os.path.normpath(os.path.abspath(p))`).
pub fn lexical_clean_abspath(raw: &Path) -> PathBuf {
    let base = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(raw)
    };
    let stripped = strip_verbatim_prefix(&base);

    let mut out = PathBuf::new();
    for comp in stripped.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(seg) => out.push(seg),
        }
    }
    out
}

/// Produce the canonical case-folded history/cache key matching Python's `os.path.normcase(os.path.abspath(p))`.
/// On Windows: backslash-separated, verbatim-stripped, Unicode lowercased string.
pub fn normalize_path_key(path: &Path) -> String {
    let clean = lexical_clean_abspath(path);
    clean
        .to_string_lossy()
        .replace('/', r"\")
        .to_lowercase()
}

/// Format milliseconds into `MM:SS` or `HH:MM:SS`.
pub fn format_time_ms(ms: i64) -> String {
    let clamped = ms.max(0);
    let total_sec = (clamped / 1000) as u64;
    format_duration_secs_u64(total_sec)
}

/// Format seconds (`f64`) into `MM:SS`, `HH:MM:SS`, or `"Unavailable"` when `<= 0`.
pub fn format_duration_opt(seconds: Option<f64>) -> String {
    match seconds {
        Some(s) if s.is_finite() && s > 0.0 => format_duration_secs_u64(s.round() as u64),
        _ => "Unavailable".to_string(),
    }
}

pub fn format_duration_secs_u64(total_sec: u64) -> String {
    let hours = total_sec / 3600;
    let minutes = (total_sec % 3600) / 60;
    let seconds = total_sec % 60;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

/// Format integer with thousands commas (e.g., `1234567` -> `"1,234,567"`).
pub fn format_with_commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (idx, ch) in s.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

/// Detailed file size formatter matching Python `format_file_size`.
pub fn format_file_size(size_bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = size_bytes as f64;
    if size_bytes < 1024 {
        format!("{size_bytes} B")
    } else if b < MB {
        format!("{:.2} KB ({} bytes)", b / KB, format_with_commas(size_bytes))
    } else if b < GB {
        format!("{:.2} MB ({} bytes)", b / MB, format_with_commas(size_bytes))
    } else {
        format!("{:.2} GB ({} bytes)", b / GB, format_with_commas(size_bytes))
    }
}

/// Compact file size formatter for header badges.
pub fn format_file_size_short(size_bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = size_bytes as f64;
    if size_bytes < 1024 {
        format!("{size_bytes} B")
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{:.2} GB", b / GB)
    }
}

/// Bitrate formatter (`kbps` / `Mbps`).
pub fn format_bitrate(bps: Option<u64>) -> String {
    let Some(bps) = bps.filter(|&v| v > 0) else {
        return "Unavailable".to_string();
    };
    let kbps = (bps as f64) / 1000.0;
    if kbps >= 1000.0 {
        format!(
            "{:.2} Mbps ({} kbps)",
            kbps / 1000.0,
            format_with_commas(kbps.round() as u64)
        )
    } else {
        format!("{} kbps", format_with_commas(kbps.round() as u64))
    }
}

/// Greatest common divisor for aspect ratio reduction.
pub fn gcd_u32(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    a.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_time_and_size_formatters() {
        assert_eq!(format_time_ms(0), "00:00");
        assert_eq!(format_time_ms(65_400), "01:05");
        assert_eq!(format_time_ms(3_661_000), "01:01:01");
        assert_eq!(format_file_size(512), "512 B");
        assert_eq!(format_file_size_short(1_048_576), "1.0 MB");
        assert_eq!(format_bitrate(Some(2_500_000)), "2.50 Mbps (2,500 kbps)");
    }

    #[test]
    fn test_normalize_path_key_matches_python() {
        let p = Path::new(r"H:/Black torch\BLACK TORCH - Tập 02 [Việt sub].mp4");
        assert_eq!(
            normalize_path_key(p),
            r"h:\black torch\black torch - tập 02 [việt sub].mp4"
        );
    }
}
