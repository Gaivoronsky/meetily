import type { Transcript } from '@/types';

/**
 * The voice model of a company that writes every finished meeting. It gets the sound of everybody, so a recording is
 * only sent if the choice was there before it has begun, and has not changed until its end. The session storage survives
 * a page that is loaded again during a recording. A recovered recording is not sent.
 */
const CHOICE = 'companyAfterRecording';
const AT_START = 'company_at_recording_start';
/** Less speech is not worth its price */
const SHORTEST_SPEECH = 5;

/** The ID of the voice model, or null: the text of the recording stays */
export const readCompanyChoice = () => localStorage.getItem(CHOICE) || null;

export function keepCompanyChoice(model: string | null) {
  if (model) localStorage.setItem(CHOICE, model);
  else localStorage.removeItem(CHOICE);
}

/** Every recording that starts comes here. */
export function rememberCompanyChoice() {
  sessionStorage.setItem(AT_START, readCompanyChoice() ?? '');
}

export const forgetCompanyChoice = () => sessionStorage.removeItem(AT_START);

/** Who may get the sound of the recording that has just ended. Only once. */
export function takeCompany(lines: Array<Pick<Transcript, 'text' | 'duration'>>): string | null {
  const atStart = sessionStorage.getItem(AT_START);
  forgetCompanyChoice();
  const speech = lines.reduce((seconds, { text, duration }) => seconds + (/[\p{L}\p{N}]/u.test(text) ? duration ?? 0 : 0), 0);
  return atStart && atStart === readCompanyChoice() && speech >= SHORTEST_SPEECH ? atStart : null;
}
