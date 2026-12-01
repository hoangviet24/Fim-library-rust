pub mod series;

pub use series::{group_indices_by_series, parse_series_info, ParsedSeriesInfo};

use std::path::{Path, PathBuf};

use crate::config::VALID_VIDEO_EXTENSIONS;
use crate::filesystem::{safe_walk_videos, scan_sibling_videos};
use crate::security::{validate_media_input, SecurityError};

/// Represents a loaded collection of video groups scanned from a directory or a single opened file.
#[derive(Debug, Clone, Default)]
pub struct VideoLibrary {
    pub root_folder_label: String,
    pub groups: Vec<(String, Vec<PathBuf>)>,
}

impl VideoLibrary {
    pub fn from_directory(root_folder: &Path) -> Result<Self, SecurityError> {
        let groups = safe_walk_videos(root_folder, VALID_VIDEO_EXTENSIONS, 25, 20_000)?;
        Ok(Self {
            root_folder_label: root_folder.to_string_lossy().to_string(),
            groups,
        })
    }

    pub fn from_single_file(file_path: &Path) -> Result<(PathBuf, Self), SecurityError> {
        let safe_file = validate_media_input(&file_path.to_string_lossy(), VALID_VIDEO_EXTENSIONS)?;
        let folder_label = safe_file
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| safe_file.to_string_lossy().to_string());
        let siblings = scan_sibling_videos(&safe_file, VALID_VIDEO_EXTENSIONS);
        let groups = vec![("Tập phim cùng thư mục".to_string(), siblings)];

        Ok((
            safe_file,
            Self {
                root_folder_label: folder_label,
                groups,
            },
        ))
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty() || self.groups.iter().all(|(_, v)| v.is_empty())
    }

    pub fn first_video(&self) -> Option<PathBuf> {
        self.groups
            .iter()
            .flat_map(|(_, list)| list.iter())
            .next()
            .cloned()
    }
}
