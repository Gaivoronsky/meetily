import { invoke } from '@tauri-apps/api/core';
import { dayLabel } from './time';

// People of all meetings, matching src-tauri/src/database/repositories/person.rs

export interface Person {
  id: string;
  /** Several people can have the same one */
  name: string;
  /** Those in which the person said something */
  meetings: number;
  /** Seconds of speech in all of them */
  seconds: number;
  /** When the newest of them began: RFC 3339 in local time, or null if the date is unknown */
  last: string | null;
}

/** A line of a transcript */
export interface Remark {
  id: string;
  text: string;
  /** Seconds from the beginning of the meeting, or null in imported texts without times */
  start: number | null;
}

/** A meeting in which a person said something */
export interface PersonMeeting {
  id: string;
  title: string;
  /** Like `Person.last` */
  started: string | null;
  /** Seconds of speech of the person there, also of remarks that a search has not found */
  seconds: number;
  remarks: Remark[];
}

/** Who a speaker of a meeting is, as the user says */
export type Who =
  /** Whoever has this name, or somebody new */
  | { kind: 'name'; name: string }
  | { kind: 'person'; id: string }
  /** Somebody new, also if others have this name */
  | { kind: 'new'; name: string }
  | { kind: 'nobody' };

/** What changes something gives all people, as they are then */
export const PeopleAPI = {
  /** Whoever was in the newest meeting comes first */
  list: () => invoke<Person[]>('get_people'),
  /** What this person said. A query without a word finds everything */
  meetings: (id: string, query: string) => invoke<PersonMeeting[]>('get_person_meetings', { id, query }),
  /** In all meetings */
  rename: (id: string, name: string) => invoke<Person[]>('rename_person', { id, name }),
  /** Both are `intoId` from now on */
  merge: (fromId: string, intoId: string) => invoke<Person[]>('merge_people', { fromId, intoId }),
  /** The name stays in the meetings, as text */
  remove: (id: string) => invoke<Person[]>('delete_person', { id }),
};

/** Whether a speaker with this name is somebody, without regard to capitals. The same rule as `is_person` in person.rs */
export function isPerson(name: string): boolean {
  const text = name.trim();
  return text !== '' && !/^(you|me|them|others|speaker \d+)$/i.test(text);
}

/** Without regard to capitals, as Rust compares names */
export const isSameName = (one: string, other: string) => one.trim().toLowerCase() === other.trim().toLowerCase();

/** Whom Rust takes for a name, see `find_or_add_near` in person.rs: exactly this name comes before one with other capitals. */
export function personNamed<T extends { name: string }>(name: string, people: T[]): T | undefined {
  return people.find((person) => person.name === name.trim()) ?? people.find((person) => isSameName(person.name, name));
}

export const meetingsInWords = (count: number) => (count === 0 ? 'no meetings' : `${count.toLocaleString('en-US')} ${count === 1 ? 'meeting' : 'meetings'}`);

/** "last yesterday" or "last Nov 27". Null without a meeting, and if its date is unknown */
export function lastInWords({ last }: Person): string | null {
  if (!last) return null;
  const day = dayLabel(new Date(last));
  return `last ${['Today', 'Yesterday'].includes(day) ? day.toLowerCase() : day}`;
}

/** "12 meetings, last yesterday" */
export const personInWords = (person: Person) => [meetingsInWords(person.meetings), lastInWords(person)].filter(Boolean).join(', ');

/** Those with this text in the name, without regard to capitals */
export const findPeople = (people: Person[], text: string) => people.filter(({ name }) => name.toLowerCase().includes(text.trim().toLowerCase()));
