import type { MeetingCard } from '@/hooks/useMeetingCards';

export interface TranscriptMatch {
  /** Id of the meeting */
  id: string;
  /** The found text with about 100 letters on each side */
  matchContext: string;
}

/** The first match of every meeting. */
export function firstMatches(found: TranscriptMatch[]): Map<string, string> {
  const matches = new Map<string, string>();
  for (const { id, matchContext } of found) {
    if (!matches.has(id)) matches.set(id, matchContext);
  }
  return matches;
}

/** Meetings with the query in the title, in the name of the program or in the transcript. */
export function findMeetings(cards: MeetingCard[], query: string, matches: Map<string, string>): MeetingCard[] {
  const wanted = query.toLowerCase();
  return cards.filter(({ id, title, program }) => matches.has(id) || [title, program?.name].some((text) => text?.toLowerCase().includes(wanted)));
}

/** An empty text means everything */
export interface MeetingFilter {
  /** Not older than this many days */
  days: string;
  length: string;
  /** Name that the user has given */
  speaker: string;
  /** Name from the calendar */
  attendee: string;
  /** ID of the template of the summary */
  template: string;
}

export const NO_FILTER: MeetingFilter = { days: '', length: '', speaker: '', attendee: '', template: '' };
export const isFiltering = (filter: MeetingFilter) => Object.values(filter).some(Boolean);

const LENGTHS: Record<string, (minutes: number) => boolean> = {
  short: (minutes) => minutes <= 15,
  middle: (minutes) => minutes > 15 && minutes <= 60,
  long: (minutes) => minutes > 60,
};

export function filterMeetings(cards: MeetingCard[], { days, length, speaker, attendee, template }: MeetingFilter, now = Date.now()): MeetingCard[] {
  const oldest = now - Number(days) * 24 * 60 * 60 * 1000;
  return cards.filter((card) => (
    (!days || (card.started !== null && Date.parse(card.started) >= oldest))
    && (!length || LENGTHS[length](card.seconds / 60))
    && (!speaker || card.speakers.some(({ name }) => name === speaker))
    && (!attendee || card.attendees.includes(attendee))
    && (!template || card.template === template)
  ));
}

const inOrder = (names: string[]) => [...new Set(names)].sort((a, b) => a.localeCompare(b));

/** Everybody with a name, in alphabetical order. "Speaker 1" is someone else in every meeting. */
export const speakerNames = (cards: MeetingCard[]) => inOrder(cards.flatMap(({ speakers }) => speakers.flatMap(({ name }) => name ?? [])));

/** Everybody who was invited, also if they did not speak */
export const attendeeNames = (cards: MeetingCard[]) => inOrder(cards.flatMap(({ attendees }) => attendees));

/** Pieces of the text. Every second one is the query, as it is written in the text. */
export function splitByQuery(text: string, query: string): string[] {
  if (!query) return [text];
  const literal = query.replace(/[\\^$.*+?()[\]{}|/]/g, '\\$&');
  return text.split(new RegExp(`(${literal})`, 'giu'));
}

/** Cuts the beginning, so that the match is in the first line of a card. */
export function snippet(context: string, query: string): string {
  const BEFORE = 40;
  const [before] = splitByQuery(context, query);
  if (before.length <= BEFORE || before === context) return context;
  const words = before.slice(-BEFORE);
  return `…${words.slice(words.indexOf(' ') + 1)}${context.slice(before.length)}`;
}
