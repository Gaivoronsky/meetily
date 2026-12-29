import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const modules = ['@tauri-apps/api/core', 'sonner', '../../src/components/ui/dialog'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
afterAll(() => { modules.forEach((name, index) => mock.module(name, () => originals[index])); });

/** What Rust answers, or throws if it is an Error */
let answers: Record<string, unknown>;
const invoke = mock(async (command: string, _args?: unknown) => {
  const answer = answers[command];
  if (answer instanceof Error) throw answer.message;
  return answer;
});
const showSuccess = mock((_title: string, _options?: { description?: string }) => {});
const showError = mock((_title: string, _options?: { description?: string }) => {});
mock.module('@tauri-apps/api/core', () => ({ ...originals[0], invoke }));
mock.module('sonner', () => ({ ...originals[1], toast: { success: showSuccess, error: showError } }));
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;
mock.module(modules[2], () => ({
  ...originals[2], DialogContent: Pass, DialogHeader: Pass, DialogTitle: Pass, DialogDescription: Pass, DialogFooter: Pass,
  Dialog: ({ open, children }: { open: boolean; children?: React.ReactNode }) => (open ? <>{children}</> : null),
}));
const { OtherPrograms } = await import('../../src/components/Dictation/OtherPrograms');

let view: ReactTestRenderer;
const text = () => JSON.stringify(view.toJSON());
const button = (name: string) => view.root.findAll(({ type, props }) => type === 'button' && props['aria-label'] === name)[0];
const click = (name: string) => act(async () => { button(name).props.onClick(); });

beforeEach(async () => {
  for (const call of [invoke, showSuccess, showError]) call.mockClear();
  answers = { get_dictation_script: { path: null, problem: null } };
  await act(async () => { view = create(<OtherPrograms />); });
});
afterEach(async () => { await act(async () => { view.unmount(); }); });

test('no script runs until one is chosen, and its whole path is shown', async () => {
  expect(text()).toContain('Off.');
  expect(button('Run no script')).toBeUndefined();
  const path = '/Users/me/Scripts/a very long name of a folder/after dictation.sh';
  answers.choose_dictation_script = { path, problem: null };
  await click('Choose the script');
  // The page names no file
  expect(invoke.mock.calls.at(-1)).toEqual(['choose_dictation_script']);
  expect(text()).toContain(path);
  answers.forget_dictation_script = { path: null, problem: null };
  await click('Run no script');
  expect(text()).not.toContain(path);
});

test('a refused script changes nothing, and a failure is shown', async () => {
  answers.choose_dictation_script = new Error('Other users of this Mac can change /tmp/a.sh');
  await click('Choose the script');
  expect(showError.mock.calls[0][1]?.description).toContain('Other users');
  expect(text()).toContain('Off.');
  answers.choose_dictation_script = { path: '/a.sh', problem: 'It was stopped after 30 seconds' };
  await click('Choose the script');
  expect(text()).toContain('It was stopped after 30 seconds');
});

const labelled = (label: string) => view.root.findAll(({ type, props }) => type === 'button' && [props.children].flat().includes(label))[0];
const press = (label: string) => act(async () => { labelled(label).props.onClick(); });
const count = { added: 1200, known: 2, too_old: 1, unusable: 3 };
const found = {
  count, first: '2026-03-03T12:00:00+00:00', last: '2026-11-12T12:00:00+00:00', example: 'See you on Monday.',
  columns: [{ part: 'text', name: 'formattedText' }, { part: 'time', name: 'timestamp' }],
};
const LEFT_OUT = '2 were there already. 1 is older than you keep dictations. 3 had no text or no time, or could not be read.';

test('nothing is imported before the user has seen what was understood', async () => {
  answers.read_old_dictations = null;
  await click('Import a file');
  expect(invoke.mock.calls.at(-1)).toEqual(['read_old_dictations', { fromFolder: false }]);
  expect(labelled('Import')).toBeUndefined();

  answers.read_old_dictations = found;
  await click('Import a folder');
  expect(invoke.mock.calls.at(-1)).toEqual(['read_old_dictations', { fromFolder: true }]);
  for (const part of ['Import 1,200 dictations?', 'From Mar 3, 2026 to Nov 12, 2026.', LEFT_OUT, 'formattedText', 'timestamp', 'See you on Monday.']) expect(text()).toContain(part);
  await press('Cancel');
  expect(invoke.mock.calls.at(-1)).toEqual(['forget_old_dictations']);
  expect(text()).not.toContain('formattedText');
  expect(invoke.mock.calls.some(([command]) => command === 'import_dictations')).toBe(false);

  await click('Import a file');
  answers.import_dictations = { ...count, added: 1 };
  await press('Import');
  // The page names no file here either
  expect(invoke.mock.calls.at(-1)).toEqual(['import_dictations']);
  expect(showSuccess.mock.calls).toEqual([['1 dictation imported', { description: LEFT_OUT }]]);
  expect(labelled('Import')).toBeUndefined();
});

test('what is there already is not offered', async () => {
  answers.read_old_dictations = { count: { added: 0, known: 5, too_old: 0, unusable: 0 }, first: null, last: null, example: null, columns: found.columns };
  await click('Import a file');
  expect(text()).toContain('There is nothing new to import');
  expect(text()).toContain('5 were there already.');
  expect(labelled('Import')).toBeUndefined();
  await press('Close');
  expect(text()).not.toContain('nothing new');
});

test('a failed import says why', async () => {
  answers.read_old_dictations = new Error('There are no dictations in it');
  await click('Import a file');
  expect(showError.mock.calls[0][1]?.description).toBe('There are no dictations in it');
  expect(button('Import a file').props.disabled).toBe(false);
  answers.read_old_dictations = found;
  await click('Import a file');
  answers.import_dictations = new Error('The disk is full');
  await press('Import');
  expect(showError.mock.calls[1][1]?.description).toBe('The disk is full');
  expect(showSuccess).not.toHaveBeenCalled();
  expect(labelled('Import')).toBeUndefined();
});
