/// Supported audio file extensions for import and retranscription.
///
/// Includes native Symphonia formats (MP4, M4A, M4B, WAV, MP3, FLAC, OGG, OGA, AAC)
/// and FFmpeg-backed formats (MOV, MKV, WebM, OPUS, AIFF, WMA).
/// The same list is in src/constants/audioFormats.ts and in the fileAssociations of tauri.macos.conf.json.
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp4", "m4a", "m4b", "wav", "mp3", "flac", "ogg", "oga", "opus", "aac", "mov", "mkv", "webm", "aiff", "aif", "wma"
];
