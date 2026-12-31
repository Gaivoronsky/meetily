import { expect, test } from 'bun:test';
import { dayLabel, formatDuration, groupByDay, meetingLength, startInWords, thisWeek, timeOfDay } from '../../src/lib/time';

const now = new Date(2026, 11, 28, 0, 30);

test('durations get hours only when there are any', () => {
  expect([5.9, 754, 3599, 3600, 7530].map(formatDuration)).toEqual(['00:05', '12:34', '59:59', '1:00:00', '2:05:30']);
  expect([42, 1040, 3600, 5400].map(meetingLength)).toEqual(['42 s', '17 min', '1 h', '1 h 30 min']);
});

test('days are counted by the calendar, not by 24 hours', () => {
  expect(dayLabel(new Date(2026, 11, 28, 0, 5), now)).toBe('Today');
  expect(dayLabel(new Date(2026, 11, 27, 23, 55), now)).toBe('Yesterday');
  expect(dayLabel(new Date(2026, 11, 22), now)).toBe('Tuesday');
  expect(dayLabel(new Date(2026, 11, 21), now)).toBe('Dec 21');
  expect(dayLabel(new Date(2025, 10, 27), now)).toBe('Nov 27, 2025');
});

test('the start of a meeting has its day and its time, if they are known', () => {
  const date = new Date(2025, 10, 27, 14, 5);
  expect(startInWords(date.toISOString())).toBe(`Nov 27, 2025, ${timeOfDay(date)}`);
  expect(startInWords(null)).toBe('Unknown date');
});

test('meetings of a day share a label, and meetings without a date come last', () => {
  const at = (day: number | null) => ({ started: day === null ? null : new Date(2026, 11, day, 9).toISOString() });
  const groups = groupByDay([at(null), at(28), at(28), at(27)], now);
  expect(groups.map(({ day, items }) => [day, items.length])).toEqual([['Today', 2], ['Yesterday', 1], ['Unknown date', 1]]);
});

test('the week starts on Monday, also on a Sunday', () => {
  const at = (day: number, seconds: number) => ({ started: new Date(2026, 11, day, 9).toISOString(), seconds });
  const meetings = [at(28, 60), at(27, 600), at(21, 30), at(20, 5), { started: null, seconds: 7 }];
  expect(thisWeek(meetings, new Date(2026, 11, 28, 12))).toEqual({ count: 1, seconds: 60 });
  expect(thisWeek(meetings.slice(1), new Date(2026, 11, 27, 12))).toEqual({ count: 2, seconds: 630 });
});
