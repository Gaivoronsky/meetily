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

/** Meetings with the query in the title or in the transcript. */
export function findMeetings(cards: MeetingCard[], query: string, matches: Map<string, string>): MeetingCard[] {
  const wanted = query.toLowerCase();
  return cards.filter(({ id, title }) => matches.has(id) || title.toLowerCase().includes(wanted));
}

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
