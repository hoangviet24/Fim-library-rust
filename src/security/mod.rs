pub mod integrity;
pub mod media_guard;
pub mod path_guard;
pub mod privacy;

pub use integrity::{
    generate_integrity_manifest, validate_ipc_payload, verify_contained_file,
    verify_runtime_integrity, IntegrityReport,
};
pub use media_guard::{
    check_disguised_or_invalid_media, find_safe_ffprobe, get_safe_thumbnail_path,
    get_safe_vlc_args, run_ffprobe_safely, sanitize_metadata_text, validate_media_input,
};
pub use path_guard::{
    is_path_contained, is_reparse_point_or_symlink, validate_directory_path, validate_new_filename,
    validate_path, validate_video_path, AuthorizedScope, ErrorCode, SecurityError,
};
pub use privacy::{
    clear_application_data, is_directory_writable, is_running_as_admin, sanitize_for_log,
    ClearDataReport,
};
