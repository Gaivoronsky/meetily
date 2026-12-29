import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { newMode, type DictationMode } from '../../src/lib/dictation';

const paths = ['../../src/contexts/ConfigContext', '../../src/hooks/useShortcutOwner', '../../src/components/Dictation/languageModel', '@tauri-apps/api/core'];
const originals = await Promise.all(paths.map(async (path) => [path, { ...await import(path) }] as const));
const Nothing = () => null;
const parts = ['ClaudeCodeStatus', 'Settings/ShortcutRow', 'Dictation/IconPicker', 'Dictation/VoiceModel'].map((name) => `../../src/components/${name}`);
const originalParts = await Promise.all(parts.map(async (path) => [path, { ...await import(path) }] as const));
const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
beforeEach(() => { Object.defineProperty(globalThis, 'window', { configurable: true, value: Object.assign(new EventTarget(), { setTimeout, clearTimeout }) }); });
afterAll(() => { for (const [path, exports] of [...originals, ...originalParts]) mock.module(path, () => exports); });

let provider = 'localWhisper';
mock.module(paths[0], () => ({ ...originals[0][1], useConfig: () => ({ isModelConfigSaved: true, transcriptModelConfig: { provider, model: 'large-v3' } }) }));
mock.module(paths[1], () => ({ ...originals[1][1], useShortcutOwner: () => () => null }));
mock.module(paths[2], () => ({ ...originals[2][1], useSummaryModelAbout: () => () => '' }));
mock.module(paths[3], () => ({ ...originals[3][1], invoke: async () => [] }));
mock.module(parts[0], () => ({ ...originalParts[0][1], ClaudeCodeStatus: Nothing }));
mock.module(parts[1], () => ({ ...originalParts[1][1], ShortcutRow: Nothing }));
mock.module(parts[2], () => ({ ...originalParts[2][1], IconPicker: Nothing }));
mock.module(parts[3], () => ({ ...originalParts[3][1], VoiceModelRows: Nothing }));
const { ModeEditor } = await import('../../src/components/Dictation/ModeEditor');
const { SearchSelect } = await import('../../src/components/SearchSelect');

let view: ReactTestRenderer;
let mode: DictationMode;
const show = async (next: DictationMode) => {
  mode = next;
  const draw = () => <ModeEditor mode={mode} others={[]} onDelete={() => {}} onChange={async (changed) => { mode = changed; return true; }} />;
  await act(async () => { view = create(draw()); });
  return () => act(async () => { view.update(draw()); });
};
const text = () => JSON.stringify(view.toJSON());
const languages = () => view.root.findByType(SearchSelect).props.options as Array<{ value: string; label: string }>;
afterEach(async () => {
  await act(async () => { view.unmount(); });
  provider = 'localWhisper';
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow);
  else Reflect.deleteProperty(globalThis, 'window');
});

test('a mode has all languages of Whisper and their spellings', async () => {
  await show(newMode('message', 'id'));
  const codes = languages().map(({ value }) => value);
  for (const code of ['default', 'auto', 'auto-translate', 'da', 'ro', 'kk', 'en-GB', 'zh-Hant']) expect(codes.filter((other) => other === code)).toHaveLength(1);
  await act(async () => { view.root.findByType(SearchSelect).props.onChange('en-GB'); });
  expect(mode.language).toBe('en-GB');
  await act(async () => { view.root.findByType(SearchSelect).props.onChange('default'); });
  expect(mode.language).toBeNull();
});

test('a spelling says when it needs a language model', async () => {
  await show({ ...newMode('voice_to_text', 'id'), language: 'en-GB' });
  expect(text()).toContain('British spelling needs a preset with a language model.');
  await act(async () => { view.unmount(); });
  await show({ ...newMode('message', 'id'), language: 'en-GB' });
  expect(text()).not.toContain('British spelling needs');
});

test('Parakeet is not told a language', async () => {
  provider = 'parakeet';
  await show(newMode('message', 'id'));
  expect(view.root.findByType(SearchSelect).props.disabled).toBe(true);
  expect(languages().map(({ value }) => value)).toEqual(['default', 'auto']);
});

test('a greeting that was not said is a choice of mails, and off at first', async () => {
  const update = await show(newMode('mail', 'id'));
  const choice = () => view.root.findAllByProps({ id: 'mode-greets', role: 'switch' })[0];
  expect(choice().props['aria-checked']).toBe(false);
  expect(view.root.findAllByProps({ id: 'mode-closing' })).toHaveLength(0);
  await act(async () => { view.root.findByProps({ id: 'mode-greets' }).props.onCheckedChange(true); });
  expect(mode.always_greets).toBe(true);
  await update();
  expect(text()).toContain('The language model gets it.');
  await act(async () => { view.unmount(); });
  await show(newMode('note', 'id'));
  expect(choice()).toBeUndefined();
});

test('own instructions tell which parts they can name', async () => {
  await show(newMode('custom', 'id'));
  for (const part of ['“dictation”', '“application”', '“selected text”', '“copied text”']) expect(text()).toContain(part);
});
