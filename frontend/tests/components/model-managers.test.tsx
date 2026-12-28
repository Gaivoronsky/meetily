import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const paths = [
  '@tauri-apps/api/core', '@tauri-apps/api/event', '../../src/components/ConfirmationModel/confirmation-modal',
];
const originals = await Promise.all(paths.map(async (path) => [path, { ...await import(path) }] as const));
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });

let answers: Record<string, unknown>;
const invoke = mock(async (command: string): Promise<unknown> => {
  if (answers[command] instanceof Error) throw answers[command];
  return answers[command];
});
const unlisten = mock(() => {});
const listen = mock(async () => unlisten);
mock.module('@tauri-apps/api/core', () => ({ invoke }));
mock.module('@tauri-apps/api/event', () => ({ listen }));
mock.module('../../src/components/ConfirmationModel/confirmation-modal', () => ({ ConfirmationModal: () => null }));
const { ModelManager } = await import('../../src/components/WhisperModelManager');
const { BuiltInModelManager } = await import('../../src/components/BuiltInModelManager');
const { ApiKeyInput } = await import('../../src/components/ApiKeyInput');

let view: ReactTestRenderer;
const show = (element: React.ReactElement) => act(async () => { view = create(element); });
const labels = () => view.root.findAllByType('button').map((button) => button.props['aria-label']);
const calls = (command: string) => invoke.mock.calls.filter(([name]) => name === command).length;

beforeEach(() => {
  answers = {};
  for (const fn of [invoke, unlisten, listen]) fn.mockClear();
});
afterEach(async () => { await act(async () => view.unmount()); });

test('a list that could not be loaded is not loaded again by every render of its parent', async () => {
  answers.whisper_get_available_models = new Error('Engine not initialized');
  await show(<ModelManager onModelSelect={() => {}} />);
  await act(async () => view.update(<ModelManager onModelSelect={() => {}} />));
  expect(calls('whisper_get_available_models')).toBe(1);

  await act(async () => view.root.findByType('button').props.onClick());
  expect(calls('whisper_get_available_models')).toBe(2);
});

test('stops listening also if another engine is chosen before the listeners are ready', async () => {
  answers.whisper_get_available_models = [];
  act(() => { view = create(<ModelManager />); });
  expect(unlisten).not.toHaveBeenCalled();
  await act(async () => view.unmount());
  expect(listen).toHaveBeenCalledTimes(3);
  expect(unlisten.mock.calls.length).toBeGreaterThanOrEqual(3);
});

test('the chosen built-in model can be deleted only if its file is damaged', async () => {
  const model = (type: string) => ({
    name: 'gemma3:1b', display_name: 'Gemma', status: { type }, size_mb: 1019, context_size: 32768, description: 'Fast', gguf_file: '',
  });
  answers.builtin_ai_list_models = [model('available')];
  await show(<BuiltInModelManager selectedModel="gemma3:1b" onModelSelect={() => {}} />);
  expect(labels()).toEqual([]);
  await act(async () => view.unmount());

  answers.builtin_ai_list_models = [model('corrupted')];
  await show(<BuiltInModelManager selectedModel="gemma3:1b" onModelSelect={() => {}} />);
  expect(labels()).toEqual(['Delete Gemma', 'Repair Gemma']);
});

test('the first letter of a new key does not lock the field', async () => {
  const Form = () => {
    const [key, setKey] = React.useState('');
    const [isLocked, setIsLocked] = React.useState(true);
    return <ApiKeyInput id="key" value={key} onChange={setKey} isLocked={isLocked} onLockedChange={setIsLocked} />;
  };
  await show(<Form />);
  await act(async () => view.root.findByType('input').props.onChange({ target: { value: 's' } }));
  expect(view.root.findByType('input').props.disabled).toBe(false);
});
