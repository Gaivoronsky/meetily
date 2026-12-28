import { invoke } from '@tauri-apps/api/core';

// Speakers of a saved meeting, matching src-tauri/src/database/repositories/speaker.rs

export interface MeetingSpeaker {
  /** "spk_0", "spk_1", ...: what `Transcript.speaker` refers to */
  key: string;
  /** Name given by the user */
  name: string | null;
  /** Seconds of speech */
  seconds: number;
}

/** Hex values, because Tailwind does not generate classes used only in src/lib. */
const COLORS = [
  '#2563eb', '#db2777', '#059669', '#d97706', '#7c3aed',
  '#0891b2', '#dc2626', '#65a30d', '#c026d3', '#475569',
];

function speakerIndex(key: string): number {
  const match = /^spk_(\d+)$/.exec(key);
  return match ? Number(match[1]) : 0;
}

export function speakerColor(key: string): string {
  return COLORS[speakerIndex(key) % COLORS.length];
}

export function defaultSpeakerName(key: string): string {
  return `Speaker ${speakerIndex(key) + 1}`;
}

export function speakerName(key: string, speakers: MeetingSpeaker[]): string {
  return speakers.find((speaker) => speaker.key === key)?.name || defaultSpeakerName(key);
}

/** "Anna: text" for copying and summaries; just the text when the speaker is unknown. */
export function textWithSpeaker(
  transcript: { text: string; speaker?: string | null },
  speakers: MeetingSpeaker[]
): string {
  return transcript.speaker
    ? `${speakerName(transcript.speaker, speakers)}: ${transcript.text}`
    : transcript.text;
}

export const SpeakersAPI = {
  list: (meetingId: string) => invoke<MeetingSpeaker[]>('get_meeting_speakers', { meetingId }),
  rename: (meetingId: string, speakerKey: string, name: string) => (
    invoke<MeetingSpeaker[]>('rename_meeting_speaker', { meetingId, speakerKey, name })
  ),
  merge: (meetingId: string, fromKey: string, intoKey: string) => (
    invoke<MeetingSpeaker[]>('merge_meeting_speakers', { meetingId, fromKey, intoKey })
  ),
};

/** Names for exporting `transcripts`. Without them the default names are used. */
export async function speakersOf(
  meetingId: string,
  transcripts: Array<{ speaker?: string | null }>
): Promise<MeetingSpeaker[]> {
  if (!transcripts.some(({ speaker }) => speaker)) return [];
  try {
    return await SpeakersAPI.list(meetingId);
  } catch (error) {
    console.error('Failed to load speaker names:', error);
    return [];
  }
}
