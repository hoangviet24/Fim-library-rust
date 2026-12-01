pub mod engine;
pub mod metadata;
pub mod segments;
pub mod vlc_ffi;

pub use engine::{ChapterMarker, FrameSnapshot, MediaEngine, PlayerState, TrackOption};
pub use metadata::{
    extract_video_metadata, invalidate_metadata_cache, AudioStreamInfo, GeneralMetadata,
    SubtitleStreamInfo, VideoMetadataResult, VideoStreamInfo,
};
pub use segments::{
    detect_segments_from_chapters, EpisodeSegments, SegmentAnalysisWorker, SegmentPrompt,
};
pub use vlc_ffi::VlcApi;
