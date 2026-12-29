import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const modules = ['@tauri-apps/api/core', 'sonner'];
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

test('an import tells what came and what did not', async () => {
  answers.import_dictations = null;
  await click('Import a file');
  expect(invoke.mock.calls.at(-1)).toEqual(['import_dictations', { fromFolder: false }]);
  expect(showSuccess).not.toHaveBeenCalled();
  answers.import_dictations = { added: 1, known: 2, too_old: 1, unusable: 3 };
  await click('Import a folder');
  expect(invoke.mock.calls.at(-1)).toEqual(['import_dictations', { fromFolder: true }]);
  expect(showSuccess.mock.calls).toEqual([['1 dictation imported', {
    description: '2 were there already. 1 is older than you keep dictations. 3 had no text or no time, or could not be read.',
  }]]);
  answers.import_dictations = { added: 5, known: 0, too_old: 0, unusable: 0 };
  await click('Import a folder');
  expect(showSuccess.mock.calls[1]).toEqual(['5 dictations imported', { description: undefined }]);
  answers.import_dictations = new Error('There are no dictations in it');
  await click('Import a file');
  expect(showError.mock.calls[0][1]?.description).toBe('There are no dictations in it');
  expect(button('Import a file').props.disabled).toBe(false);
});
