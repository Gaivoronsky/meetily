import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { renderToStaticMarkup } from 'react-dom/server';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import type { ClaudeChange, VocabularyEntry } from '../../src/lib/dictation';

const modules = ['@tauri-apps/api/core', 'next/navigation', 'sonner', '../../src/contexts/DictationContext'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
afterAll(() => { modules.forEach((name, index) => mock.module(name, () => originals[index])); });

let changes: ClaudeChange[];
let entries: VocabularyEntry[];
let pathname: string;
let failure: string | null;
let redraw: () => void;
const calls: Array<[string, any]> = [];
const push = mock((_path: string) => {});
const info = mock((_title: string, _options: any) => {});
const dismiss = mock((_id: string) => {});
const showError = mock((_title: string, _options: any) => {});
mock.module('@tauri-apps/api/core', () => ({
  ...originals[0],
  invoke: async (command: string, args: any) => {
    calls.push([command, args]);
    if (failure) throw failure;
    changes = command === 'keep_claude_changes' ? [] : changes.filter(({ before, after }) => (after ?? before)!.word !== args.word);
  },
}));
mock.module('next/navigation', () => ({ ...originals[1], usePathname: () => pathname, useRouter: () => ({ push }) }));
mock.module('sonner', () => ({ ...originals[2], toast: { info, dismiss, error: showError } }));
mock.module(modules[3], () => ({
  ...originals[3],
  useDictation: () => {
    const [, count] = React.useReducer((value: number) => value + 1, 0);
    redraw = count;
    return { overview: { vocabulary: entries, claude_changes: changes }, error: null, reload: async () => { redraw(); }, changeVocabulary: () => {} };
  },
}));
const { ClaudeChangesNotice } = await import('../../src/components/Dictation/ClaudeChanges');
const { default: VocabularyPage } = await import('../../src/app/vocabulary/page');

const change = (word: string, before: string | null | undefined, after: string | null, at: number): ClaudeChange => ({
  before: before === undefined ? null : { word, replacement: before },
  after: after === null ? null : { word, replacement: after, by_claude: true },
  at: `2026-12-29T10:00:0${at}.000000Z`,
});
let view: ReactTestRenderer;
const open = (page: React.ReactElement) => act(async () => { view = create(page); });
const text = () => JSON.stringify(view.toJSON());
const click = (name: string) => act(async () => {
  view.root.findAll(({ type, props }) => type === 'button' && (props.title === name || props.children === name))[0].props.onClick();
});

beforeEach(() => {
  changes = [change('sign', 'Best, Anna', null, 4), change('my address', 'Main Street 1', 'Side Street 2', 3), change('Priya', null, 'Priya K.', 2), change('nordwind', undefined, 'Nordwind GmbH', 1)];
  entries = [{ word: 'my address', replacement: 'Side Street 2', by_claude: true }, { word: 'Meetily', replacement: null }];
  pathname = '/meetings';
  failure = null;
  calls.length = 0;
  [push, info, dismiss, showError].forEach((called) => called.mockClear());
});
afterEach(async () => { await act(async () => { view.unmount(); }); });

test('changes of Claude are told once, and the message leads to them', async () => {
  await open(<ClaudeChangesNotice />);
  expect(info).toHaveBeenCalledTimes(1);
  const { description, action, duration } = info.mock.calls[0][1];
  const said = renderToStaticMarkup(description);
  expect(said).toContain('The replacement of “sign” is removed');
  expect(said).toContain('“my address” writes “Side Street 2”');
  expect(said).toContain('1 more');
  expect(duration).toBe(Infinity);
  action.onClick();
  expect(push).toHaveBeenCalledWith('/vocabulary');
  // The same state is loaded again with every focus of the window
  changes = structuredClone(changes);
  await act(async () => { redraw(); });
  expect(info).toHaveBeenCalledTimes(1);
  changes = [change('team-sync', undefined, 'Monday 10:00', 5), ...changes];
  await act(async () => { redraw(); });
  expect(info).toHaveBeenCalledTimes(2);
  // Kept or undone
  changes = [];
  await act(async () => { redraw(); });
  expect(dismiss).toHaveBeenCalledTimes(1);
});

test('the page of the vocabulary shows them itself', async () => {
  pathname = '/vocabulary';
  await open(<ClaudeChangesNotice />);
  expect(info).not.toHaveBeenCalled();
});

test('every change says what was there before, and can be undone or kept', async () => {
  await open(<VocabularyPage />);
  for (const part of ['Changed by Claude', 'Before: ', 'Main Street 1', 'Removed. ', 'Best, Anna', 'Before, it was a word without a replacement', 'New', 'by Claude']) expect(text()).toContain(part);
  await click('Undo the change of my address');
  expect(calls).toEqual([['undo_claude_change', { word: 'my address' }]]);
  expect(text()).not.toContain('Main Street 1');
  await click('Keep all');
  // Until the newest that was shown, and not what comes meanwhile
  expect(calls[1]).toEqual(['keep_claude_changes', { until: '2026-12-29T10:00:04.000000Z' }]);
  expect(text()).not.toContain('Changed by Claude');
  // It is still marked in the list
  expect(text()).toContain('by Claude');
});

test('a word that has only lost its replacement says so', async () => {
  changes = [{ before: { word: 'sign', replacement: 'Best, Anna' }, after: { word: 'Sign', replacement: null }, at: '2026-12-29T10:00:01.000000Z' }];
  entries = [];
  await open(<><ClaudeChangesNotice /><VocabularyPage /></>);
  expect(text()).toContain('Removed. ');
  expect(text()).toContain('Best, Anna');
  expect(text()).not.toContain('is replaced with');
  expect(renderToStaticMarkup(info.mock.calls[0][1].description)).toContain('The replacement of “Sign” is removed');
});

test('a change that cannot be undone says why', async () => {
  failure = 'The word was changed after that, so it stays as it is now.';
  await open(<VocabularyPage />);
  await click('Undo the change of sign');
  expect(showError.mock.calls[0]).toEqual(['Could not undo the change', { description: failure }]);
});
