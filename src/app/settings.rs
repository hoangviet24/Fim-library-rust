use crate::history::HistoryService;
use crate::player::MediaEngine;
use crate::ui::landing::{LibrarySort, LibraryViewMode, LibraryViewState};
use crate::ui::sidebar::PlaylistDensity;

/// Restore persisted user preferences from SQLite `app_settings`.
pub fn restore_user_settings(
    history: &HistoryService,
    player: &mut MediaEngine,
    playlist_width: &mut f32,
    playlist_density: &mut PlaylistDensity,
    library_view: &mut LibraryViewState,
    auto_detect_segments: &mut bool,
) {
    let saved = history.load_all_settings();
    if let Some(v) = saved.get("volume").and_then(|s| s.parse::<i32>().ok()) {
        player.set_volume(v.clamp(0, 100));
    }
    if let Some(w) = saved
        .get("playlist_width")
        .and_then(|s| s.parse::<f32>().ok())
    {
        *playlist_width = w.clamp(248.0, 420.0);
    }
    if let Some(d) = saved.get("playlist_density") {
        *playlist_density = if d == "compact" {
            PlaylistDensity::Compact
        } else {
            PlaylistDensity::Comfortable
        };
    }
    if let Some(vm) = saved.get("library_view_mode") {
        library_view.view_mode = if vm == "list" {
            LibraryViewMode::List
        } else {
            LibraryViewMode::Grid
        };
    }
    if let Some(st) = saved.get("library_sort") {
        library_view.sort = match st.as_str() {
            "size" => LibrarySort::FileSizeDesc,
            "duration" => LibrarySort::DurationDesc,
            "added" => LibrarySort::DateAddedDesc,
            "modified" => LibrarySort::LastModifiedDesc,
            "recent" => LibrarySort::RecentlyWatched,
            _ => LibrarySort::NameAsc,
        };
    }
    if let Some(gs) = saved.get("library_group_series") {
        library_view.group_by_series = gs != "false";
    }
    if let Some(ad) = saved.get("auto_detect_segments") {
        *auto_detect_segments = ad != "false";
    }
}

/// Persist user preferences to SQLite `app_settings`.
pub fn save_user_settings(
    history: &HistoryService,
    player: &MediaEngine,
    playlist_width: f32,
    playlist_density: PlaylistDensity,
    library_view: &LibraryViewState,
    auto_detect_segments: bool,
) {
    history.set_setting("volume", &player.volume().to_string());
    history.set_setting(
        "playlist_width",
        &format!("{:.1}", playlist_width.clamp(248.0, 420.0)),
    );
    history.set_setting(
        "playlist_density",
        match playlist_density {
            PlaylistDensity::Compact => "compact",
            PlaylistDensity::Comfortable => "comfortable",
        },
    );
    history.set_setting(
        "library_view_mode",
        match library_view.view_mode {
            LibraryViewMode::List => "list",
            LibraryViewMode::Grid => "grid",
        },
    );
    let sort_key = match library_view.sort {
        LibrarySort::NameAsc => "name",
        LibrarySort::FileSizeDesc => "size",
        LibrarySort::DurationDesc => "duration",
        LibrarySort::DateAddedDesc => "added",
        LibrarySort::LastModifiedDesc => "modified",
        LibrarySort::RecentlyWatched => "recent",
    };
    history.set_setting("library_sort", sort_key);
    history.set_setting(
        "library_group_series",
        if library_view.group_by_series {
            "true"
        } else {
            "false"
        },
    );
    history.set_setting(
        "auto_detect_segments",
        if auto_detect_segments {
            "true"
        } else {
            "false"
        },
    );
}
