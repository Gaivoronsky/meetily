import { expect, test } from 'bun:test';
import { findMeetings, firstMatches, snippet, splitByQuery } from '../../src/components/Meetings/search';
import type { MeetingCard } from '../../src/hooks/useMeetingCards';

const card = (id: string, title: string, program: MeetingCard['program'] = null): MeetingCard => ({ id, title, program, started: null, seconds: 0, speakers: [], excerpt: null, template: null, attendees: [] });

test('a meeting is found by its title or by its transcript, once, in the order of the list', () => {
  const cards = [card('a', 'Бюджет на год'), card('b', 'Weekly sync'), card('c', 'One on one')];
  const matches = firstMatches([
    { id: 'c', matchContext: 'первый бюджет' }, { id: 'c', matchContext: 'второй' }, { id: 'deleted', matchContext: 'x' },
  ]);
  expect(matches.get('c')).toBe('первый бюджет');
  expect(findMeetings(cards, 'бюджет', matches).map(({ id }) => id)).toEqual(['a', 'c']);
  expect(findMeetings(cards, '', new Map())).toHaveLength(3);
});

test('a meeting is also found by the program in which it was held', () => {
  const cards = [card('a', 'Weekly sync', { id: 'us.zoom.xos', name: 'Zoom' }), card('b', 'Zoom or Teams?'), card('c', 'Budget', { id: 'com.google.Chrome', name: 'Google Chrome' })];
  expect(findMeetings(cards, 'zoom', new Map()).map(({ id }) => id)).toEqual(['a', 'b']);
  // Its bundle identifier is not a word that the user knows
  expect(findMeetings(cards, 'xos', new Map())).toEqual([]);
});

test('matches are marked as they are written, and signs of the query are only text', () => {
  expect(splitByQuery('Релиз и релиз', 'релиз')).toEqual(['', 'Релиз', ' и ', 'релиз', '']);
  expect(splitByQuery('Why? (a+b) - ok', '(a+b) -')).toEqual(['Why? ', '(a+b) -', ' ok']);
  expect(splitByQuery('No match', 'x')).toEqual(['No match']);
  expect(splitByQuery('Text', '')).toEqual(['Text']);
});

test('the match is near the beginning of the snippet, after a whole word', () => {
  const context = `...${'длинное начало '.repeat(6)}потом Евро растёт`;
  const short = snippet(context, 'евро');
  expect(short).toStartWith('…');
  expect(short).toEndWith('потом Евро растёт');
  expect(short.indexOf('Евро')).toBeLessThan(45);
  expect(short.slice(1).split(' ')[0]).toMatch(/^(длинное|начало)$/);
  expect(snippet('Евро растёт', 'евро')).toBe('Евро растёт');
  expect(snippet(context, 'нет такого')).toBe(context);
});

test('the filter knows dates, lengths, named speakers and who was invited', async () => {
  const { attendeeNames, filterMeetings, isFiltering, NO_FILTER, speakerNames } = await import('../../src/components/Meetings/search');
  const now = Date.parse('2026-12-29T12:00:00Z');
  const card = (id: string, started: string | null, minutes: number, names: Array<string | null>, template: string | null = null, attendees: string[] = []) => (
    { id, template, attendees, program: null, title: id, started, seconds: minutes * 60, excerpt: null, speakers: names.map((name, index) => ({ key: `spk_${index}`, name, seconds: 1 })) }
  );
  const cards = [card('new', '2026-12-28T10:00:00Z', 15, ['Boris', null]), card('old', '2026-12-01T10:00:00Z', 61, ['Anna', 'Boris'], null, ['Vera', 'Anna']), card('unknown', null, 30, [], 'retro')];
  const ids = (filter: Partial<typeof NO_FILTER>) => filterMeetings(cards, { ...NO_FILTER, ...filter }, now).map(({ id }) => id);
  expect(ids({})).toEqual(['new', 'old', 'unknown']);
  expect(ids({ days: '7' })).toEqual(['new']);
  expect(ids({ days: '30' })).toEqual(['new', 'old']);
  expect([ids({ length: 'short' }), ids({ length: 'middle' }), ids({ length: 'long' })]).toEqual([['new'], ['unknown'], ['old']]);
  expect([ids({ speaker: 'Boris' }), ids({ speaker: 'Boris', length: 'long' }), ids({ speaker: 'Speaker 2' })]).toEqual([['new', 'old'], ['old'], []]);
  expect([ids({ template: 'retro' }), ids({ template: 'gone' })]).toEqual([['unknown'], []]);
  expect([ids({ attendee: 'Vera' }), ids({ attendee: 'Boris' })]).toEqual([['old'], []]);
  expect(speakerNames(cards)).toEqual(['Anna', 'Boris']);
  expect(attendeeNames(cards)).toEqual(['Anna', 'Vera']);
  expect([isFiltering(NO_FILTER), isFiltering({ ...NO_FILTER, days: '7' })]).toEqual([false, true]);
});
