/**
 * A recording that continues a finished meeting. It is saved as a meeting of its own and joined to the old one then,
 * see src-tauri/src/audio/join.rs. The session storage survives a page that is loaded again during a recording.
 */
const WANTED = 'continue_meeting_wanted';
const RUNNING = 'continue_meeting';
/** A start that did not come must not catch a later recording. The first start can wait for permissions. */
const WAITS = 10 * 60_000;

export interface ContinuedMeeting { id: string; title: string }

export function wantToContinue({ id, title }: ContinuedMeeting, now = Date.now()) {
  sessionStorage.setItem(WANTED, JSON.stringify({ id, title, at: now }));
}

/** Every recording asks here when it has started. Returns the meeting that it continues. */
export function recordingHasStarted(now = Date.now()): ContinuedMeeting | null {
  const wanted = JSON.parse(sessionStorage.getItem(WANTED) ?? 'null') as (ContinuedMeeting & { at: number }) | null;
  sessionStorage.removeItem(WANTED);
  sessionStorage.removeItem(RUNNING);
  if (!wanted || now - wanted.at > WAITS) return null;
  const meeting = { id: wanted.id, title: wanted.title };
  sessionStorage.setItem(RUNNING, JSON.stringify(meeting));
  return meeting;
}

/** The meeting that the running recording continues */
export const continuedMeeting = (): ContinuedMeeting | null => JSON.parse(sessionStorage.getItem(RUNNING) ?? 'null');

/** For the end of the recording. Only once. */
export function takeContinued(): ContinuedMeeting | null {
  const meeting = continuedMeeting();
  forgetContinued();
  return meeting;
}

/** The start was refused or has failed. A recording that runs already keeps what it continues. */
export function forgetWanted() {
  sessionStorage.removeItem(WANTED);
}

export function forgetContinued() {
  sessionStorage.removeItem(WANTED);
  sessionStorage.removeItem(RUNNING);
}
