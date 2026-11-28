use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::utils::{lexical_clean_abspath, normalize_path_key};

#[derive(Debug, Clone)]
pub struct PlaylistEntry {
    pub path: PathBuf,
    pub norm_key: String,
    pub display_name: String,
    pub search_lower: String,
}

impl PlaylistEntry {
    pub fn new(path: PathBuf) -> Self {
        let clean = lexical_clean_abspath(&path);
        let norm_key = normalize_path_key(&clean);
        let display_name = clean
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Unknown Video")
            .to_string();
        let search_lower = display_name.to_lowercase();
        Self {
            path: clean,
            norm_key,
            display_name,
            search_lower,
        }
    }
}

/// Manages grouped playlists, active subfolder group, instant search filtering,
/// current episode selection, next/prev navigation, and file mutations.
#[derive(Debug, Clone, Default)]
pub struct PlaylistManager {
    groups: Vec<(String, Vec<PathBuf>)>,
    current_group: String,
    episodes: Vec<PlaylistEntry>,
    search_query: String,
    selected_norm_key: Option<String>,
}

impl PlaylistManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_groups(&mut self, groups: Vec<(String, Vec<PathBuf>)>) {
        self.groups = groups;
        if self.groups.is_empty() {
            self.current_group.clear();
            self.episodes.clear();
            self.selected_norm_key = None;
            return;
        }

        let target_group = if self.groups.iter().any(|(g, _)| g == &self.current_group) {
            self.current_group.clone()
        } else {
            self.groups[0].0.clone()
        };
        self.select_group(&target_group);
    }

    pub fn group_names_with_counts(&self) -> Vec<(String, usize)> {
        self.groups.iter().map(|(g, v)| (g.clone(), v.len())).collect()
    }

    pub fn group_count(&self) -> usize {
        self.groups.len()
    }

    pub fn current_group(&self) -> &str {
        &self.current_group
    }

    pub fn select_group(&mut self, group_name: &str) {
        if let Some((_, paths)) = self.groups.iter().find(|(g, _)| g == group_name) {
            self.current_group = group_name.to_string();
            self.episodes = paths.iter().cloned().map(PlaylistEntry::new).collect();
        }
    }

    pub fn search_query(&self) -> &str {
        &self.search_query
    }

    pub fn set_search_query(&mut self, query: impl Into<String>) {
        self.search_query = query.into();
    }

    pub fn total_in_current_group(&self) -> usize {
        self.episodes.len()
    }

    pub fn all_episodes(&self) -> &[PlaylistEntry] {
        &self.episodes
    }

    pub fn filtered_episodes(&self) -> Vec<&PlaylistEntry> {
        let q = self.search_query.trim().to_lowercase();
        if q.is_empty() {
            self.episodes.iter().collect()
        } else {
            self.episodes
                .iter()
                .filter(|e| e.search_lower.contains(&q))
                .collect()
        }
    }

    pub fn select_episode(&mut self, file_path: &Path) {
        let target_key = normalize_path_key(file_path);
        // Switch group automatically if the file lives in another group
        if !self.episodes.iter().any(|e| e.norm_key == target_key) {
            if let Some((grp, _)) = self
                .groups
                .iter()
                .find(|(_, list)| list.iter().any(|p| normalize_path_key(p) == target_key))
                .cloned()
            {
                self.select_group(&grp);
            }
        }
        self.selected_norm_key = Some(target_key);
    }

    pub fn clear_selection(&mut self) {
        self.selected_norm_key = None;
    }

    pub fn selected_norm_key(&self) -> Option<&str> {
        self.selected_norm_key.as_deref()
    }

    pub fn current_index(&self) -> Option<usize> {
        let sel = self.selected_norm_key.as_ref()?;
        self.episodes.iter().position(|e| &e.norm_key == sel)
    }

    pub fn prev_episode(&self) -> Option<PathBuf> {
        let idx = self.current_index()?;
        if idx > 0 {
            Some(self.episodes[idx - 1].path.clone())
        } else {
            None
        }
    }

    pub fn next_episode(&self) -> Option<PathBuf> {
        let idx = self.current_index()?;
        if idx + 1 < self.episodes.len() {
            Some(self.episodes[idx + 1].path.clone())
        } else {
            None
        }
    }

    /// Add one or more validated video paths to the active playlist group without duplicates.
    pub fn add_videos(&mut self, new_paths: &[PathBuf]) -> Vec<PathBuf> {
        if self.current_group.is_empty() || !self.groups.iter().any(|(g, _)| g == &self.current_group) {
            self.current_group = "Danh sách phát".to_string();
            self.groups.push((self.current_group.clone(), Vec::new()));
        }

        let mut existing: HashSet<String> = self.episodes.iter().map(|e| e.norm_key.clone()).collect();
        let mut added = Vec::new();

        for raw in new_paths {
            let abs = lexical_clean_abspath(raw);
            if !abs.is_file() {
                continue;
            }
            let key = normalize_path_key(&abs);
            if existing.insert(key) {
                if let Some((_, list)) = self.groups.iter_mut().find(|(g, _)| g == &self.current_group) {
                    list.push(abs.clone());
                }
                self.episodes.push(PlaylistEntry::new(abs.clone()));
                added.push(abs);
            }
        }

        added
    }

    /// Update an episode's path and display title across all groups after an on-disk rename.
    pub fn rename_video(&mut self, old_path: &Path, new_path: &Path) {
        let old_key = normalize_path_key(old_path);
        let new_abs = lexical_clean_abspath(new_path);
        let new_key = normalize_path_key(&new_abs);

        for (_, list) in &mut self.groups {
            for p in list {
                if normalize_path_key(p) == old_key {
                    *p = new_abs.clone();
                }
            }
        }

        for ep in &mut self.episodes {
            if ep.norm_key == old_key {
                *ep = PlaylistEntry::new(new_abs.clone());
            }
        }

        if self.selected_norm_key.as_deref() == Some(old_key.as_str()) {
            self.selected_norm_key = Some(new_key);
        }
    }

    /// Remove a video from the playlist (without deleting from disk unless caller also deletes),
    /// returning the adjacent candidate path (next, or previous if last) when available.
    pub fn remove_video(&mut self, target_path: &Path) -> Option<PathBuf> {
        let target_key = normalize_path_key(target_path);

        for (_, list) in &mut self.groups {
            list.retain(|p| normalize_path_key(p) != target_key);
        }

        let removed_idx = self.episodes.iter().position(|e| e.norm_key == target_key);
        if let Some(idx) = removed_idx {
            self.episodes.remove(idx);
            if !self.episodes.is_empty() {
                let next_idx = idx.min(self.episodes.len() - 1);
                return Some(self.episodes[next_idx].path.clone());
            }
        }
        None
    }
}
