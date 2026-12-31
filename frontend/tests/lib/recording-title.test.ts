import { afterAll, beforeEach, expect, mock, test } from 'bun:test';

const core = '@tauri-apps/api/core';
const original = { ...await import(core) };
const globals = ['localStorage', 'sessionStorage'].map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const);
afterAll(() => {
  mock.module(core, () => original);
  for (const [name, descriptor] of globals) {
    if (descriptor) Object.defineProperty(globalThis, name, descriptor);
    else Reflect.deleteProperty(globalThis, name);
  }
});

let titles: Record<string, string>;
let failure: string | null;
mock.module(core, () => ({
  ...original,
  invoke: async (command: string, { meetingId, title }: { meetingId: string; title: string }) => {
    expect(command).toBe('api_save_meeting_title');
    if (failure) throw failure;
    titles[meetingId] = title;
  },
}));
const { forgetRecordingTitle, hasTypedTitle, keepRecordingTitle, readRecordingTitle, saveRecordingTitle } = await import('../../src/lib/recordingTitle');

const storage = () => {
  const values = new Map<string, string>();
  return {
    getItem: (key: string) => values.get(key) ?? null, setItem: (key: string, value: string) => { values.set(key, value); }, removeItem: (key: string) => { values.delete(key); },
  };
};
/** A recording begins, as TranscriptContext notes it */
const record = (id: string) => {
  sessionStorage.setItem('indexeddb_current_meeting_id', id);
  forgetRecordingTitle();
};
beforeEach(() => {
  [titles, failure] = [{}, null];
  for (const [name] of globals) Object.defineProperty(globalThis, name, { configurable: true, writable: true, value: storage() });
  record('meeting-1');
});

test('the title goes to the meeting once, and stays if that fails', async () => {
  keepRecordingTitle(' New office ');
  expect(readRecordingTitle()).toBe(' New office ');
  failure = 'locked';
  await expect(saveRecordingTitle('m')).rejects.toBe('locked');
  expect([readRecordingTitle(), hasTypedTitle('m')]).toEqual([' New office ', false]);
  failure = null;
  expect(await saveRecordingTitle('m')).toBe('New office');
  expect([titles, readRecordingTitle()]).toEqual([{ m: 'New office' }, '']);
  expect(await saveRecordingTitle('n')).toBeNull();
  expect(titles).toEqual({ m: 'New office' });
});

test('spaces are no title, and nothing comes from an earlier recording', async () => {
  keepRecordingTitle('  ');
  expect(await saveRecordingTitle('m')).toBeNull();
  keepRecordingTitle('New office');
  record('meeting-2');
  expect(readRecordingTitle()).toBe('');
  expect(await saveRecordingTitle('m')).toBeNull();
  expect([titles, hasTypedTitle('m')]).toEqual([{}, false]);
});

test('after two crashes the title goes to the recording that it was typed for', async () => {
  record('meeting-2');
  keepRecordingTitle('New office');
  expect(await saveRecordingTitle('older', 'meeting-1')).toBeNull();
  expect(await saveRecordingTitle('last', 'meeting-2')).toBe('New office');
  expect(titles).toEqual({ last: 'New office' });
});

test('it is known which meetings have a title from the user, but not for ever', async () => {
  for (let i = 0; i < 250; i++) {
    keepRecordingTitle(`Talk ${i}`);
    await saveRecordingTitle(`m${i}`);
  }
  expect([hasTypedTitle('m249'), hasTypedTitle('m100'), hasTypedTitle('m0'), hasTypedTitle('other')]).toEqual([true, true, false, false]);
});
