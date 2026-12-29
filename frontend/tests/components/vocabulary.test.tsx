import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import type { VocabularyEntry } from '../../src/lib/dictation';

const contextPath = '../../src/contexts/DictationContext';
const original = { ...await import(contextPath) };
afterAll(() => { mock.module(contextPath, () => original); });

let entries: VocabularyEntry[];
let redraw: () => void;
function useDictation() {
  const [, count] = React.useReducer((value: number) => value + 1, 0);
  redraw = count;
  return {
    overview: { vocabulary: entries }, error: null, reload: async () => {},
    changeVocabulary: (change: (all: VocabularyEntry[]) => VocabularyEntry[]) => { entries = change(entries); redraw(); },
  };
}
mock.module(contextPath, () => ({ ...original, useDictation }));
const { default: VocabularyPage } = await import('../../src/app/vocabulary/page');

let view: ReactTestRenderer;
const field = (name: string) => view.root.findAll(({ type, props }) => (type === 'input' || type === 'textarea') && props['aria-label'] === name)[0];
const type = (name: string, value: string) => act(async () => { field(name).props.onChange({ target: { value } }); });
const press = async (name: string, key: string, keys: { shiftKey?: boolean; metaKey?: boolean } = {}) => {
  const event = { key, shiftKey: false, metaKey: false, nativeEvent: { isComposing: false }, preventDefault: mock(() => {}), ...keys };
  await act(async () => { field(name).props.onKeyDown(event); });
  return event;
};
const button = (title: string) => view.root.findAll(({ type, props }) => type === 'button' && props.title === title)[0];

beforeEach(async () => {
  entries = [{ word: 'Meetily', replacement: null }, { word: 'my address', replacement: 'Example Street 1\nBerlin' }];
  await act(async () => { view = create(<VocabularyPage />); });
});
afterEach(async () => { await act(async () => { view.unmount(); }); });

test('a replacement can have several lines', async () => {
  await type('Word', 'sign');
  await press('Word', 'Enter', { metaKey: true });
  expect(field('Replace with').type).toBe('textarea');
  await type('Replace with', 'Best');
  const event = await press('Replace with', 'Enter', { shiftKey: true });
  // The field itself makes the line
  expect(event.preventDefault).not.toHaveBeenCalled();
  expect(entries).toHaveLength(2);
  await type('Replace with', 'Best\nAnna');
  expect(field('Replace with').props.rows).toBe(2);
  await press('Replace with', 'Enter');
  expect(entries[0]).toEqual({ word: 'sign', replacement: 'Best\nAnna' });
  expect(field('Word').props.value).toBe('');
});

test('an entry is changed in its place', async () => {
  await act(async () => { button('Change my address').props.onClick(); });
  expect(field('Word').props.value).toBe('my address');
  expect(field('Replace with').props.value).toBe('Example Street 1\nBerlin');
  // The others stay in sight
  expect(button('Change Meetily')).toBeDefined();
  await type('Replace with', 'Example Street 2');
  await press('Replace with', 'Enter');
  expect(entries).toEqual([{ word: 'Meetily', replacement: null }, { word: 'my address', replacement: 'Example Street 2' }]);
});

test('a replacement by Claude is the own one after a change, and stays marked without', async () => {
  entries = [{ word: 'clean up', replacement: 'rm -r build', by_claude: true }, { word: 'my mail', replacement: 'me@example.com', by_claude: true }];
  await act(async () => { view.update(<VocabularyPage />); });
  await act(async () => { button('Change clean up').props.onClick(); });
  await press('Replace with', 'Enter');
  expect(entries).toEqual([{ word: 'clean up', replacement: 'rm -r build' }, { word: 'my mail', replacement: 'me@example.com', by_claude: true }]);
});

test('Esc leaves an entry as it was, and a word is there only once', async () => {
  const before = structuredClone(entries);
  await act(async () => { button('Change my address').props.onClick(); });
  await type('Word', 'meetily');
  await press('Word', 'Enter');
  expect(entries).toEqual(before);
  await press('Word', 'Escape');
  expect(field('Word').props.value).toBe('');
  expect(field('Replace with')).toBeUndefined();
  expect(entries).toEqual(before);
});

test('a file that is no vocabulary adds nothing', async () => {
  const read = (text: string, size = text.length) => act(async () => {
    const file = view.root.findByProps({ type: 'file' }).props;
    await file.onChange({ target: { files: [{ size, text: async () => text }], value: 'words.csv' } });
  });
  const words = (count: number) => Array.from({ length: count }, (_, index) => `Word ${index}`).join('\n');
  await read(words(5001));
  await read('Kubernetes', 3 * 1024 * 1024 + 1);
  await read('Stra\uFFFDe');
  expect(entries).toHaveLength(2);
  await read('[{"from":"my mail","to":"anna@example.com"}]');
  expect(entries[0]).toEqual({ word: 'my mail', replacement: 'anna@example.com' });
  await read(words(5000));
  expect(entries).toHaveLength(5003);
});
