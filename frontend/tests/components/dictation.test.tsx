import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { newMode } from '../../src/lib/dictation';

const modules = ['@tauri-apps/api/core', '@tauri-apps/api/event', 'sonner'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
afterAll(() => { modules.forEach((name, index) => mock.module(name, () => originals[index])); });

let stored: any;
let failure: string | null;
const calls: Array<[string, any]> = [];
const showError = mock((_title: string, _options?: unknown) => {});
mock.module('@tauri-apps/api/core', () => ({
  ...originals[0],
  invoke: async (command: string, args?: any) => {
    if (command === 'get_dictation_overview') return structuredClone(stored);
    calls.push([command, args]);
    if (failure) throw failure;
    if (command.startsWith('set_dictation_')) Object.assign(stored, structuredClone(args));
  },
}));
mock.module('@tauri-apps/api/event', () => ({ ...originals[1], listen: async () => () => {} }));
mock.module('sonner', () => ({ ...originals[2], toast: { error: showError, success: () => {} } }));
const { DictationProvider, useDictation } = await import('../../src/contexts/DictationContext');
const { PermissionCard } = await import('../../src/components/Dictation/PermissionCard');

let dictation: ReturnType<typeof useDictation>;
function Probe() {
  dictation = useDictation();
  return <PermissionCard />;
}
let view: ReactTestRenderer;
const show = () => act(async () => { view = create(<DictationProvider><Probe /></DictationProvider>); });

beforeEach(() => {
  Object.defineProperty(globalThis, 'window', { configurable: true, value: new EventTarget() });
  failure = null;
  calls.length = 0;
  showError.mockClear();
  stored = {
    supported: true, trusted: false, sees_screen: false, vocabulary: [], modes: { active: 'a', modes: [newMode('voice_to_text', 'a')] },
    settings: { shortcut: 'alt+Space', push_to_talk: null, mouse_button: null, change_mode: null, answer: null, cancel: 'Escape', send: null, send_key: null, shift_sends: false, effects: 'soft', volume: 0.7, other_sound: 'mute', auto_paste: true, window_stays: false, types_text: false, keep_clipboard: true, clipboard_history: false, draws: false, allow_links: false, links_asked: false, keep_days: null, keep_model_seconds: 300, raises_microphone: false, starred_microphones: [], hidden_microphones: [], menu_bar_dictates: false, shows_in_dock: true },
  };
});
afterEach(async () => {
  await act(async () => { view.unmount(); });
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow); else delete (globalThis as any).window;
});

test('two changes in a row are both saved', async () => {
  await show();
  await act(async () => {
    dictation.changeSettings({ volume: 0.2 });
    dictation.changeSettings({ effects: 'off' });
  });
  expect(stored.settings).toMatchObject({ volume: 0.2, effects: 'off' });
  expect(dictation.overview!.settings).toMatchObject({ volume: 0.2, effects: 'off' });
});

test('after a failure the stored value is shown', async () => {
  await show();
  failure = 'disk is full';
  await act(async () => { dictation.changeVocabulary(() => [{ word: 'x', replacement: null }]); });
  expect(showError).toHaveBeenCalledTimes(1);
  expect(dictation.overview!.vocabulary).toEqual([]);
});

test('the permission is asked for and the card goes when it is given', async () => {
  await show();
  const button = view.root.findAllByType('button')[0];
  stored.trusted = true;
  await act(async () => { button.props.onClick(); });
  expect(calls.map(([command]) => command)).toContain('ask_for_dictation_permission');
  expect(view.toJSON()).toBeNull();
});
