import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { newMode } from '../../src/lib/dictation';

const paths = ['@tauri-apps/api/core', '@tauri-apps/api/event', 'sonner', '../../src/components/ui/dialog', '../../src/contexts/SettingsContext'];
const originals = await Promise.all(paths.map(async (path) => ({ ...await import(path) })));
const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
afterAll(() => { paths.forEach((path, index) => mock.module(path, () => originals[index])); });

let recording: any;
let dictation: any;
let refused: Array<{ keys: string; by_mac: boolean }>;
const events = new Map<string, () => void>();
const asked = mock((_shortcuts: string[]) => {});
const warning = mock((_title: string, _options: any) => {});
const openSettings = mock((_section: string) => {});
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;
const replace = (index: number, parts: object) => mock.module(paths[index], () => ({ ...originals[index], ...parts }));
replace(0, {
  invoke: async (command: string, args?: any) => {
    if (command === 'get_recording_window_settings') return structuredClone(recording);
    if (command === 'set_recording_window_settings') Object.assign(recording, args.settings);
    if (command === 'get_dictation_overview') return structuredClone(dictation);
    if (command === 'set_dictation_settings' || command === 'set_dictation_modes') Object.assign(dictation, structuredClone(args));
    if (command === 'refused_shortcuts') {
      asked(args.shortcuts);
      return refused.filter(({ keys }) => args.shortcuts.includes(keys));
    }
  },
});
replace(1, { listen: async (name: string, listener: () => void) => { events.set(name, listener); return () => {}; } });
const dismiss = mock((_id: string) => {});
replace(2, { toast: { warning, dismiss, error() {} } });
replace(3, {
  Dialog: ({ open, children }: { open: boolean; children: React.ReactNode }) => (open ? <>{children}</> : null),
  DialogContent: Pass, DialogHeader: Pass, DialogTitle: Pass, DialogDescription: Pass, DialogFooter: Pass,
});
replace(4, { useSettings: () => ({ openSettings }) });
const { DictationProvider } = await import('../../src/contexts/DictationContext');
const { RecordingWindowProvider } = await import('../../src/contexts/RecordingWindowContext');
const { SharedShortcuts } = await import('../../src/components/SharedShortcuts');

let view: ReactTestRenderer;
const open = () => act(async () => { view = create(<RecordingWindowProvider><DictationProvider><SharedShortcuts /></DictationProvider></RecordingWindowProvider>); });
const words = (node: any): string => (node === null ? '' : typeof node === 'string' ? node : Array.isArray(node) ? node.map(words).join(' ') : words(node.children));
const text = () => words(view.toJSON()).replace(/\s+/g, ' ');
const press = (name: string) => act(async () => {
  view.root.findAll((node) => node.type === 'button' && words(node.children).replace(/\s+/g, ' ').includes(name))[0].props.onClick();
});

beforeEach(() => {
  for (const spy of [asked, warning, dismiss, openSettings]) spy.mockClear();
  refused = [];
  Object.defineProperty(globalThis, 'window', { configurable: true, value: new EventTarget() });
  recording = { supported: true, style: 'classic', keep_on_screen: false, live_text: false, shortcut: 'alt+Space', template: 'standard_meeting' };
  dictation = {
    supported: true, trusted: true, sees_screen: false, vocabulary: [], modes: { active: 'a', modes: [newMode('voice_to_text', 'a')] },
    settings: { shortcut: 'alt+Space', push_to_talk: null, toggle_key: null, mouse_button: null, change_mode: 'alt+shift+KeyK', answer: 'alt+shift+Space', cancel: 'Escape', send: null, send_key: null },
  };
});
afterEach(async () => {
  await act(async () => { view.unmount(); });
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow); else delete (globalThis as any).window;
});

test('it asks at the start which of the two keeps the keys, and the other one gets its usual ones', async () => {
  await open();
  for (const part of ['Which one keeps Option+Space ?', 'Recording of meetings', 'Then Dictation: no keys', 'Then Recording of meetings: Option+Shift+R']) expect(text()).toContain(part);
  // Nothing changes before there is an answer
  expect([recording.shortcut, dictation.settings.shortcut]).toEqual(['alt+Space', 'alt+Space']);
  await press('Then Recording of meetings');
  expect([recording.shortcut, dictation.settings.shortcut]).toEqual(['alt+shift+KeyR', 'alt+Space']);
  expect(text()).toBe('');
});

test('it asks as soon as it happens, and a question that was put off comes again at the next start', async () => {
  recording.shortcut = 'alt+shift+KeyR';
  await open();
  expect(text()).toBe('');
  dictation.modes.modes[0].shortcut = 'alt+shift+KeyR';
  await act(async () => { events.get('dictation-changed')!(); });
  expect(text()).toContain('Which one keeps Option+Shift+R');
  await press('Not now');
  expect(text()).toBe('');
  await act(async () => { view.unmount(); });
  await open();
  await press('Then Recording of meetings: no keys');
  expect(dictation.modes.modes[0].shortcut).toBe('alt+shift+KeyR');
  expect(recording.shortcut).toBeNull();
});

test('nothing is asked where there are no shortcuts, or before everything is known', async () => {
  recording.supported = false;
  await open();
  expect(text()).toBe('');
  expect(asked).not.toHaveBeenCalled();
});

test('keys that macOS keeps are told, until they work', async () => {
  recording.shortcut = 'cmd+Space';
  refused = [{ keys: 'cmd+Space', by_mac: true }];
  await open();
  expect(asked.mock.calls.at(-1)![0]).toEqual(['cmd+Space', 'alt+Space', 'alt+shift+KeyK', 'alt+shift+Space', 'Escape']);
  const [, options] = warning.mock.calls.at(-1)!;
  let message!: ReactTestRenderer;
  await act(async () => { message = create(options.description); });
  expect(words(message.toJSON()).replace(/\s+/g, ' ')).toContain('Command+Space for the recording of meetings : macOS uses these keys itself.');
  options.action.onClick();
  expect(openSettings).toHaveBeenCalledWith('shortcuts');
  recording.shortcut = 'alt+shift+KeyR';
  await act(async () => { events.get('recording-window-settings-changed')!(); });
  expect(dismiss).toHaveBeenLastCalledWith('refused-shortcuts');
  expect(warning).toHaveBeenCalledTimes(1);
});
