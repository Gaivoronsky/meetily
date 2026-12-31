import { invoke } from '@tauri-apps/api/core';
import type { Who } from '@/lib/people';
import type { Transcript } from '@/types';

// Speakers of a saved meeting, matching src-tauri/src/database/repositories/speaker.rs

export interface MeetingSpeaker {
  /** "spk_0", "spk_1", ...: what `Transcript.speaker` refers to */
  key: string;
  /** Name given by the user */
  name: string | null;
  /** Seconds of speech */
  seconds: number;
  /** null without a name, for names like "You" and after the person was deleted, and always in the list of meetings */
  person_id: string | null;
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

/** How many of the others are told apart in a running recording, see src-tauri/src/diarization/live.rs */
const LIVE_VOICES = 7;
const liveVoiceKey = (voice: number) => `spk_${voice + 2}`;

/**
 * The sides of a running recording. They are no people: there can be several on each side. The voices after them are
 * people, if the user wants the others to be told apart.
 */
export const LIVE_SPEAKERS: MeetingSpeaker[] = [
  { key: 'spk_0', name: 'You', seconds: 0, person_id: null },
  { key: 'spk_1', name: 'Others', seconds: 0, person_id: null },
  { key: 'spk_2', name: 'You and others', seconds: 0, person_id: null },
  ...Array.from({ length: LIVE_VOICES }, (_, index) => ({ key: liveVoiceKey(index + 1), name: `Speaker ${index + 1}`, seconds: 0, person_id: null })),
];
const LIVE_KEYS: Record<string, string | undefined> = { microphone: 'spk_0', system: 'spk_1', both: 'spk_2' };

/** Which of the others has said a line, by its `sequence_id`. From 1. */
export type LiveVoices = Record<number, number>;

export interface LiveSpeakerUpdate {
  sequence_id: number;
  /** null: it is not clear */
  voice: number | null;
  /** Voices that have turned out to be an older one, and that one */
  joined: Array<[number, number]>;
}

export function withLiveSpeaker(voices: LiveVoices, { sequence_id, voice, joined }: LiveSpeakerUpdate): LiveVoices {
  const now = (known: number) => joined.reduce((current, [gone, stays]) => (current === gone ? stays : current), known);
  const next = joined.length > 0
    ? Object.fromEntries(Object.entries(voices).map(([line, known]) => [line, now(known)]))
    : { ...voices };
  if (voice !== null) next[sequence_id] = voice;
  return next;
}

/**
 * Keys of LIVE_SPEAKERS for the lines of a running recording, see src-tauri/src/audio/sources.rs. None before the
 * computer has played a voice: in a room everybody speaks into the same microphone.
 */
export function liveSpeakers(lines: Array<Pick<Transcript, 'source' | 'sequence_id'>>, voices: LiveVoices = {}): Array<string | undefined> {
  const hasOthers = lines.some(({ source }) => source === 'system' || source === 'both');
  return lines.map(({ source, sequence_id }) => {
    const voice = source === 'system' && sequence_id !== undefined ? voices[sequence_id] : undefined;
    if (voice) return liveVoiceKey(voice);
    return hasOthers && source ? LIVE_KEYS[source] : undefined;
  });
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

/** What the user sees while they say something about its speakers */
export interface SeenMeeting {
  meetingId: string;
  /**
   * Any line that is shown. Each new text has other ones, and after a search for speakers the same key means somebody else.
   * So Rust does nothing if this line is gone.
   */
  lineId: string;
}

/** The answer of Rust then, `DOES_NOT_FIT` in src-tauri/src/diarization/commands.rs. The lines are out of date too. */
export const CHANGED_MEANWHILE = 'This was changed meanwhile. Look at the speakers again.';

export const SpeakersAPI = {
  list: (meetingId: string) => invoke<MeetingSpeaker[]>('get_meeting_speakers', { meetingId }),
  /**
   * If this person is another speaker of the meeting already, both become one, but not if the name or the person is the same
   * as before. A name that was only text makes somebody of the speaker, also if it is the same.
   */
  name: (seen: SeenMeeting, speakerKey: string, who: Who) => (
    invoke<MeetingSpeaker[]>('name_meeting_speaker', { ...seen, speakerKey, who })
  ),
  merge: (seen: SeenMeeting, fromKey: string, intoKey: string) => (
    invoke<MeetingSpeaker[]>('merge_meeting_speakers', { ...seen, fromKey, intoKey })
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
