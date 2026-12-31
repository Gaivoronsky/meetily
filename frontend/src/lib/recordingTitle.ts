import { invoke } from '@tauri-apps/api/core';

/**
 * The title that the user types while something is recorded. As with the notes, the meeting does not exist until it is
 * saved, and the local storage also survives a crash.
 */
const KEY = 'recording_title';
/** Meetings that have got such a title. No summary replaces it */
const TYPED = 'meetings_with_typed_title';
/** So many are remembered. A summary is written soon after the recording, or by hand */
const MOST = 200;

interface TypedTitle {
  title: string;
  /** What TranscriptContext calls the recording in IndexedDB */
  recording: string | null;
}

const kept = () => JSON.parse(localStorage.getItem(KEY) ?? 'null') as TypedTitle | null;
const typed = () => JSON.parse(localStorage.getItem(TYPED) ?? '[]') as string[];

export const readRecordingTitle = () => kept()?.title ?? '';
export function keepRecordingTitle(title: string) {
  const recording = sessionStorage.getItem('indexeddb_current_meeting_id');
  localStorage.setItem(KEY, JSON.stringify({ title, recording } satisfies TypedTitle));
}
export const forgetRecordingTitle = () => localStorage.removeItem(KEY);

/** Whether the user has typed the title of this meeting during its recording */
export const hasTypedTitle = (meetingId: string) => typed().includes(meetingId);

/**
 * Gives it to the saved meeting, and returns it, or null if there is none. It stays here if that fails. A recovered
 * recording tells which one it is, because it can be an older one than the last.
 */
export async function saveRecordingTitle(meetingId: string, recording?: string): Promise<string | null> {
  const title = readRecordingTitle().trim();
  if (!title || (recording !== undefined && kept()?.recording !== recording)) return null;
  await invoke('api_save_meeting_title', { meetingId, title });
  localStorage.setItem(TYPED, JSON.stringify([...typed(), meetingId].slice(-MOST)));
  forgetRecordingTitle();
  return title;
}
