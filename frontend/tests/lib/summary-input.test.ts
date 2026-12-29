import { afterAll, beforeEach, expect, mock, test } from 'bun:test';

const originalCore = { ...await import('@tauri-apps/api/core') };
afterAll(() => { mock.module('@tauri-apps/api/core', () => originalCore); });
let notes = '';
const mockCore = () => mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke: async () => notes }));
mockCore();
const { isTooShort, isWorthASummary } = await import('../../src/lib/summaryInput');
// Again, because Bun keeps the mock of another file in modules that were loaded before
beforeEach(() => { mockCore(); });

test('a summary needs about 25 words, also in languages without spaces', () => {
  expect(isTooShort([])).toBe(true);
  expect(isTooShort(['Привет, меня слышно?', 'Да - да!'])).toBe(true);
  expect(isTooShort(['one two three four five', ...Array(4).fill('six seven eight nine ten')])).toBe(false);
  expect(isTooShort(['我们今天讨论预算。'])).toBe(true);
  expect(isTooShort(['我们今天讨论预算，下周三之前安娜会把新的计划发给大家，然后我们再决定是否需要更多的人来帮助这个项目。'])).toBe(false);
});

test('notes make a short meeting worth it', async () => {
  expect(await isWorthASummary('m', ['Hello'])).toBe(false);
  notes = 'Budget';
  expect(await isWorthASummary('m', [])).toBe(true);
});
