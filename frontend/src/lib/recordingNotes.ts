import { invoke } from '@tauri-apps/api/core';

/**
 * Notes that the user writes while something is recorded. The meeting does not exist until it is saved, so they wait
 * here. The local storage also survives a crash: the notes come back with a recovered recording.
 */
const KEY = 'recording_notes';

export const readRecordingNotes = () => localStorage.getItem(KEY) ?? '';
export const keepRecordingNotes = (notes: string) => localStorage.setItem(KEY, notes);
export const forgetRecordingNotes = () => localStorage.removeItem(KEY);

/** Gives them to the saved meeting. They stay here if that fails. */
export async function saveRecordingNotes(meetingId: string) {
  const notes = readRecordingNotes();
  if (!notes.trim()) return;
  await invoke('save_meeting_notes', { meetingId, notes });
  forgetRecordingNotes();
}
