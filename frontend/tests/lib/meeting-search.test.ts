import { expect, test } from 'bun:test';
import { findMeetings, firstMatches, snippet, splitByQuery } from '../../src/components/Meetings/search';
import type { MeetingCard } from '../../src/hooks/useMeetingCards';

const card = (id: string, title: string): MeetingCard => ({ id, title, started: null, seconds: 0, speakers: [], excerpt: null });

test('a meeting is found by its title or by its transcript, once, in the order of the list', () => {
  const cards = [card('a', 'Бюджет на год'), card('b', 'Weekly sync'), card('c', 'One on one')];
  const matches = firstMatches([
    { id: 'c', matchContext: 'первый бюджет' }, { id: 'c', matchContext: 'второй' }, { id: 'deleted', matchContext: 'x' },
  ]);
  expect(matches.get('c')).toBe('первый бюджет');
  expect(findMeetings(cards, 'бюджет', matches).map(({ id }) => id)).toEqual(['a', 'c']);
  expect(findMeetings(cards, '', new Map())).toHaveLength(3);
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
