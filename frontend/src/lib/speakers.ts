import { invoke } from '@tauri-apps/api/core';
import type { Transcript } from '@/types';

// Speakers of a saved meeting, matching src-tauri/src/database/repositories/speaker.rs

export interface MeetingSpeaker {
  /** "spk_0", "spk_1", ...: what `Transcript.speaker` refers to */
  key: string;
  /** Name given by the user */
  name: string | null;
  /** Seconds of speech */
  seconds: number;
}

/** --speaker-0 to --speaker-9 in globals.css, for both themes */
const COLORS = 10;

function speakerIndex(key: string): number {
  const match = /^spk_(\d+)$/.exec(key);
  return match ? Number(match[1]) : 0;
}

export function speakerColor(key: string): string {
  return `var(--speaker-${speakerIndex(key) % COLORS})`;
}

export function defaultSpeakerName(key: string): string {
  return `Speaker ${speakerIndex(key) + 1}`;
}

export function speakerName(key: string, speakers: MeetingSpeaker[]): string {
  return speakers.find((speaker) => speaker.key === key)?.name || defaultSpeakerName(key);
}

/** "[75:12] Anna: text". Old transcripts have the time of day instead, and imported ones can have no time. */
export function transcriptLine(line: Transcript, speakers: MeetingSpeaker[]): string {
  const { audio_start_time: start, timestamp } = line;
  const two = (value: number) => String(Math.floor(value)).padStart(2, '0');
  const time = start == null ? timestamp : `[${two(start / 60)}:${two(start % 60)}]`;
  return `${time} ${textWithSpeaker(line, speakers)}`.trimStart();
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
