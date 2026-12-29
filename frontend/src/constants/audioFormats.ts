/**
 * Supported audio file extensions for import and retranscription.
 * IMPORTANT: Keep in sync with Rust constant in src-tauri/src/audio/constants.rs
 *
 * Includes:
 * - Native formats: MP4, M4A, M4B, WAV, MP3, FLAC, OGG, OGA, AAC
 * - FFmpeg-backed: MOV, MKV, WebM, OPUS, AIFF, WMA
 */
export const AUDIO_EXTENSIONS = [
  'mp4', 'm4a', 'm4b', 'wav', 'mp3', 'flac', 'ogg', 'oga', 'opus', 'aac', 'mov', 'mkv', 'webm', 'aiff', 'aif', 'wma'
] as const;

export type AudioExtension = typeof AUDIO_EXTENSIONS[number];

export const isAudioExtension = (ext: string): ext is AudioExtension =>{
  return (AUDIO_EXTENSIONS as readonly string[]).includes(ext);
}

/**
 * Human-readable format names for display
 */
export const AUDIO_FORMAT_DISPLAY_NAMES: Record<AudioExtension, string> = {
  mp4: 'MP4',
  m4a: 'M4A',
  m4b: 'M4B',
  wav: 'WAV',
  mp3: 'MP3',
  flac: 'FLAC',
  ogg: 'OGG',
  oga: 'OGA',
  opus: 'OPUS',
  aac: 'AAC',
  mov: 'MOV',
  mkv: 'MKV',
  webm: 'WebM',
  aiff: 'AIFF',
  aif: 'AIF',
  wma: 'WMA',
};

/**
 * Get comma-separated list for UI display
 * Example: "MP4, M4A, WAV, MP3"
 */
export function getAudioFormatsDisplayList(): string {
  return AUDIO_EXTENSIONS.map(ext => AUDIO_FORMAT_DISPLAY_NAMES[ext]).join(', ');
}
