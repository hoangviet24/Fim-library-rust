use std::collections::BTreeMap;

/// Parsed offline episodic metadata for a local video file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSeriesInfo {
    /// Canonical lowercase key for grouping episodes of the same series.
    pub series_key: String,
    /// Human-friendly Series title (e.g. `"Frieren - Pháp sư tiễn táng"` or `"Frieren"`).
    pub series_title: String,
    /// Normalized season label (e.g. `"SS1"`, `"Phần 2"`, `"Mùa 1"`), if detected.
    pub season_label: Option<String>,
    /// Numeric episode index for natural ordering (`1, 2, ..., 10, 38`).
    pub episode_num: Option<u32>,
    /// True if a clear series/season/episode pattern was detected.
    pub is_episodic: bool,
}

/// Inspect a video's clean title and relative folder group (e.g. `"Frieren\\SS1"`) to determine
/// whether it belongs to an episodic series, completely offline with zero external APIs.
pub fn parse_series_info(display_name: &str, group_name: &str) -> ParsedSeriesInfo {
    // 1. Check folder hierarchy first (e.g. "Frieren\SS1", "Attack on Titan\Season 2")
    let folder_parts: Vec<&str> = group_name
        .split(['\\', '/'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    let mut folder_series: Option<String> = None;
    let mut folder_season: Option<String> = None;
    if folder_parts.len() >= 2 {
        let last = folder_parts[folder_parts.len() - 1];
        if is_season_folder_name(last) {
            folder_series = Some(folder_parts[folder_parts.len() - 2].to_string());
            folder_season = Some(normalize_season_label(last));
        }
    }

    // 2. Parse filename for season + episode markers
    let (file_series_title, file_season, ep_num, found_ep_pattern) =
        parse_filename_episode(display_name);

    let season_label = folder_season.or(file_season);

    if let Some(ref f_series) = folder_series {
        let key = normalize_series_key(f_series);
        return ParsedSeriesInfo {
            series_key: key,
            series_title: f_series.clone(),
            season_label,
            episode_num: ep_num,
            is_episodic: true,
        };
    }

    if found_ep_pattern && !file_series_title.is_empty() {
        let key = normalize_series_key(&file_series_title);
        return ParsedSeriesInfo {
            series_key: key,
            series_title: file_series_title,
            season_label,
            episode_num: ep_num,
            is_episodic: true,
        };
    }

    // Standalone movie (non-episodic)
    ParsedSeriesInfo {
        series_key: normalize_series_key(display_name),
        series_title: display_name.trim().to_string(),
        season_label: None,
        episode_num: None,
        is_episodic: false,
    }
}

/// Group an arbitrary slice of indices into either grouped series (>= 2 episodic items) or standalone movies,
/// preserving deterministic order.
pub fn group_indices_by_series<T, F>(
    items: &[T],
    mut get_info: F,
) -> (Vec<(String, String, Vec<(usize, ParsedSeriesInfo)>)>, Vec<usize>)
where
    F: FnMut(&T) -> ParsedSeriesInfo,
{
    let mut buckets: BTreeMap<String, (String, Vec<(usize, ParsedSeriesInfo)>)> = BTreeMap::new();
    let mut standalone = Vec::new();

    for (idx, item) in items.iter().enumerate() {
        let info = get_info(item);
        if info.is_episodic && !info.series_key.is_empty() {
            let entry = buckets
                .entry(info.series_key.clone())
                .or_insert_with(|| (info.series_title.clone(), Vec::new()));
            entry.1.push((idx, info));
        } else {
            standalone.push(idx);
        }
    }

    let mut series_groups = Vec::new();
    for (key, (title, mut eps)) in buckets {
        if eps.len() >= 2 {
            eps.sort_by(|a, b| {
                a.1.season_label
                    .cmp(&b.1.season_label)
                    .then_with(|| a.1.episode_num.unwrap_or(u32::MAX).cmp(&b.1.episode_num.unwrap_or(u32::MAX)))
                    .then_with(|| a.0.cmp(&b.0))
            });
            series_groups.push((key, title, eps));
        } else {
            for (idx, _) in eps {
                standalone.push(idx);
            }
        }
    }

    (series_groups, standalone)
}

fn is_season_folder_name(name: &str) -> bool {
    let low = name.trim().to_ascii_lowercase();
    if low == "ova" || low == "specials" || low == "special" {
        return true;
    }
    for prefix in ["ss", "s", "season ", "season", "phần ", "phan ", "mùa ", "mua ", "part "] {
        if let Some(rest) = low.strip_prefix(prefix) {
            let rest = rest.trim();
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                return true;
            }
        }
    }
    false
}

fn normalize_season_label(raw: &str) -> String {
    let trimmed = raw.trim();
    let low = trimmed.to_ascii_lowercase();
    if let Some(rest) = low.strip_prefix("ss") {
        let d = rest.trim();
        if !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()) {
            return format!("Mùa {d}");
        }
    }
    for prefix in ["season ", "season", "s"] {
        if let Some(rest) = low.strip_prefix(prefix) {
            let d = rest.trim();
            if !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()) {
                let n = d.parse::<u32>().unwrap_or(1);
                return format!("Mùa {n}");
            }
        }
    }
    for prefix in ["phần ", "phan ", "mùa ", "mua ", "part "] {
        if let Some(rest) = low.strip_prefix(prefix) {
            let d = rest.trim();
            if !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()) {
                let n = d.parse::<u32>().unwrap_or(1);
                return format!("Mùa {n}");
            }
        }
    }
    trimmed.to_string()
}

fn strip_leading_bracket_tags(s: &str) -> &str {
    let mut cur = s.trim();
    loop {
        if let Some(rest) = cur.strip_prefix('[') {
            if let Some(end) = rest.find(']') {
                cur = rest[end + 1..].trim();
                continue;
            }
        }
        if let Some(rest) = cur.strip_prefix('【') {
            if let Some(end) = rest.find('】') {
                cur = rest[end + '】'.len_utf8()..].trim();
                continue;
            }
        }
        break;
    }
    cur
}

fn parse_filename_episode(display_name: &str) -> (String, Option<String>, Option<u32>, bool) {
    let clean = strip_leading_bracket_tags(display_name);
    let low = clean.to_lowercase();

    // Pattern A: S01E05 / S1E12
    let bytes = low.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b's' && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 && j < bytes.len() && bytes[j] == b'e' {
                let mut k = j + 1;
                while k < bytes.len() && bytes[k].is_ascii_digit() {
                    k += 1;
                }
                if k > j + 1 {
                    let s_num = low[i + 1..j].parse::<u32>().ok();
                    let e_num = low[j + 1..k].parse::<u32>().ok();
                    let title = trim_series_tail(&clean[..i]);
                    if !title.is_empty() {
                        return (
                            title,
                            s_num.map(|n| format!("Mùa {n}")),
                            e_num,
                            true,
                        );
                    }
                }
            }
        }
    }

    // Pattern B: Vietnamese / English episode markers ("tập 24", "tap 24", "episode 12", "ep 12", "ep12")
    let markers = ["tập ", "tap ", "episode ", "ep ", "ep"];
    for marker in markers {
        if let Some(pos) = low.rfind(marker) {
            let before_ok = pos == 0
                || clean[..pos]
                    .chars()
                    .last()
                    .map(|c| !c.is_alphanumeric())
                    .unwrap_or(true);
            if !before_ok {
                continue;
            }
            let after = &clean[pos + marker.len()..];
            let digits: String = after
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if !digits.is_empty() {
                let ep_num = digits.parse::<u32>().ok();
                let (series_part, season_opt) = extract_trailing_season(&clean[..pos]);
                let title = trim_series_tail(series_part);
                if !title.is_empty() {
                    return (title, season_opt, ep_num, true);
                }
            }
        }
    }

    (clean.to_string(), None, None, false)
}

fn extract_trailing_season(prefix: &str) -> (&str, Option<String>) {
    let trimmed = trim_separators_end(prefix);
    let low = trimmed.to_lowercase();
    for marker in ["phần ", "phan ", "mùa ", "mua ", "season ", "ss", "part "] {
        if let Some(pos) = low.rfind(marker) {
            let after = trimmed[pos + marker.len()..].trim();
            if !after.is_empty() && after.chars().all(|c| c.is_ascii_digit()) {
                let n = after.parse::<u32>().unwrap_or(1);
                return (&trimmed[..pos], Some(format!("Mùa {n}")));
            }
        }
    }
    (trimmed, None)
}

fn trim_separators_end(s: &str) -> &str {
    s.trim_end_matches(|c: char| matches!(c, ' ' | '-' | '–' | '—' | '_' | '.' | '|' | ':' | ','))
}

fn trim_series_tail(s: &str) -> String {
    trim_separators_end(s).trim().to_string()
}

fn normalize_series_key(title: &str) -> String {
    title
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ')
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_vietnamese_anime_series_across_seasons_and_keeps_standalone_movies() {
        let ep1 = parse_series_info(
            "[Bản Lồng Tiếng] Frieren - Pháp sư tiễn táng - Tập 24",
            "Frieren\\SS1",
        );
        assert!(ep1.is_episodic);
        assert_eq!(ep1.series_title, "Frieren");
        assert_eq!(ep1.season_label.as_deref(), Some("Mùa 1"));
        assert_eq!(ep1.episode_num, Some(24));

        let ep2 = parse_series_info(
            "[Bản Lồng Tiếng] Frieren - Pháp sư tiễn táng - Phần 2 - Tập 38",
            "Frieren\\SS2",
        );
        assert!(ep2.is_episodic);
        assert_eq!(ep2.series_key, ep1.series_key);
        assert_eq!(ep2.season_label.as_deref(), Some("Mùa 2"));
        assert_eq!(ep2.episode_num, Some(38));

        let s01e05 = parse_series_info("Attack on Titan S01E05 - First Battle", "Phim");
        assert!(s01e05.is_episodic);
        assert_eq!(s01e05.series_title, "Attack on Titan");
        assert_eq!(s01e05.season_label.as_deref(), Some("Mùa 1"));
        assert_eq!(s01e05.episode_num, Some(5));

        let movie = parse_series_info("5cm per second", "Phim");
        assert!(!movie.is_episodic);
    }
}
