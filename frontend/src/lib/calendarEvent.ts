import { invoke } from '@tauri-apps/api/core';

/**
 * The event of the calendar that a recording belongs to, see src-tauri/src/meeting_events.rs. As with the notes, the
 * meeting does not exist until it is saved, and the local storage also survives a crash.
 */
const KEY = 'recording_event';
/** Everything that is kept about a recording is kept within seconds after it has started */
const SAME_START = 10_000;

interface CalendarEvent { title: string; attendees: string[] }

export const forgetRecordingEvent = () => localStorage.removeItem(KEY);

/** A recording has started. There is no event if the user has not switched that on. */
export async function rememberRecordingEvent() {
  forgetRecordingEvent();
  const at = Date.now();
  const event = await invoke<CalendarEvent | null>('calendar_event_for_recording');
  if (event) localStorage.setItem(KEY, JSON.stringify({ at, event }));
}

/**
 * Gives it to the saved meeting, which gets its title. Returns the title, or null if there is no event. A recovered
 * recording tells when it started, because it can be an older one than the last.
 */
export async function saveRecordingEvent(meetingId: string, startedAt?: number): Promise<string | null> {
  const kept = JSON.parse(localStorage.getItem(KEY) ?? 'null') as { at: number; event: CalendarEvent } | null;
  if (!kept || (startedAt !== undefined && Math.abs(startedAt - kept.at) > SAME_START)) return null;
  const { event } = kept;
  await invoke('keep_calendar_event', { meetingId, event });
  forgetRecordingEvent();
  return event.title || null;
}
