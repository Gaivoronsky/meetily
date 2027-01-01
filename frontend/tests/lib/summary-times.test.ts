import { expect, test } from 'bun:test';
import { lineBefore, lineNear, timeAtEnd, withoutTimes } from '../../src/lib/summaryTimes';
import type { Transcript } from '../../src/types';

test('the time of a bullet is at its end, in brackets', () => {
  const second = (text: string) => timeAtEnd(text)?.second ?? null;
  expect(['The price stays [04:06]', 'Later [75:12] ', 'By hand [1:15:12]', '[00:00]'].map(second)).toEqual([246, 4512, 4512, 0]);
  expect(['At 10:30', 'The one [04:06] is not at the end', 'No time [04:66]', 'A note [1]', 'Two days [2027-01-08]'].map(second)).toEqual([null, null, null, null, null]);
  // With the space before it
  expect(timeAtEnd('The price stays [04:06]')?.index).toBe('The price stays'.length);
});

test('a text that leaves the transcript has no times', () => {
  const summary = 'It starts at 10:30.\n\n- The price stays [04:06]\n  - Below it [75:12]\n\n## Open [questions]\n- Who does it? [05:08] \n\n| a | [01:02] |';
  expect(withoutTimes(summary)).toBe('It starts at 10:30.\n\n- The price stays\n  - Below it\n\n## Open [questions]\n- Who does it?\n\n| a | [01:02] |');
});

test('a time that somebody has typed outside of a list stays in the text', () => {
  const typed = 'The call starts at [14:30]\n\n## Final score [21:15]\n\n| a | [01:02]';
  expect(withoutTimes(typed)).toBe(typed);
  // Every item of a list, also with a second line. What comes after it is no item any more
  expect(withoutTimes('1. One [04:06]\n* Two \\\n  and more [04:53]\n\n  At [14:30]\nAt [14:30]')).toBe('1. One\n* Two \\\n  and more\n\n  At [14:30]\nAt [14:30]');
});

const lines = ([['a', 4.9], ['none', null], ['b', 246.4], ['also b', 246.9], ['c', 300]] as const)
  .map(([id, audio_start_time]) => ({ id, text: '', timestamp: '', audio_start_time: audio_start_time ?? undefined }) as Transcript);

test('a time leads to its line, or to the nearest one of another text', () => {
  expect([4, 246, 250, 290, 9000].map((second) => lineNear(lines, second))).toEqual(['a', 'b', 'b', 'c', 'c']);
  expect([lineNear([], 4), lineNear([lines[1]], 4)]).toEqual([null, null]);
});

test('a note leads to what was said before it was begun, or to the first line', () => {
  expect([0, 4, 245, 246, 299, 9000].map((second) => lineBefore(lines, second))).toEqual(['a', 'a', 'a', 'also b', 'also b', 'c']);
  expect([lineBefore([], 4), lineBefore([lines[1]], 4)]).toEqual([null, null]);
});
