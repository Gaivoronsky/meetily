import { expect, test } from 'bun:test';
import { lastDays, matchedWords, streak, totals, typingSpeed, type DictationReport } from '../../src/components/Dictation/report';
import { newMode, replaceMode, voiceCompany } from '../../src/lib/dictation';

const now = new Date(2026, 11, 29, 15);
const day = (id: string, words: number) => ({ day: id, words, duration_ms: 60_000, count: 1 });
const report: DictationReport = { days: [day('2026-12-28', 200), day('2026-12-27', 100), day('2026-12-24', 60)], places: [] };

test('days without words are shown too', () => {
  expect(lastDays(report, 4, now)).toEqual([
    { day: '2026-12-26', words: 0 }, { day: '2026-12-27', words: 100 }, { day: '2026-12-28', words: 200 }, { day: '2026-12-29', words: 0 },
  ]);
});

test('today does not end the days in a row before it is over', () => {
  expect(streak(report, now)).toBe(2);
  expect(streak(report, new Date(2026, 11, 30, 1))).toBe(0);
  expect(streak({ ...report, days: [day('2026-12-29', 1), ...report.days] }, now)).toBe(3);
});

test('saved time is the time of typing without the time of speaking', () => {
  expect(totals(report, 40)).toEqual({ words: 360, count: 3, speed: 120, savedMinutes: 6 });
  expect(totals({ days: [], places: [] }, 40)).toEqual({ words: 0, count: 0, speed: 0, savedMinutes: 0 });
});

test('one slip does not spoil the speed of typing', () => {
  const sample = 'one two three four five six seven eight nine ten';
  // 49 letters with the spaces, in 12 seconds
  expect(typingSpeed(sample, sample, 12)).toBe(49);
  expect(typingSpeed(sample, sample.replace('three', 'thre'), 12)).toBe(43);
  expect(typingSpeed(sample, sample.replace('three ', ''), 12)).toBe(43);
  expect(typingSpeed(sample, 'something else', 12)).toBeNull();
  expect(Array.from(matchedWords(sample, 'one x three four'))).toEqual([0, 2, 3]);
});

test('a kind of programs belongs to one mode', () => {
  const [first, second] = [{ ...newMode('mail', 'a'), categories: ['mail', 'messages'] as const }, newMode('message', 'b')];
  const next = replaceMode([{ ...first, categories: [...first.categories] }, second], { ...second, categories: ['messages'] });
  expect(next.map(({ categories }) => categories)).toEqual([['mail'], ['messages']]);
});

test('the company that gets the sound', () => {
  expect(voiceCompany({ voice_model: null })).toBeNull();
  expect(voiceCompany({ voice_model: 'deepgram/nova-3' })).toBe('Deepgram');
});
