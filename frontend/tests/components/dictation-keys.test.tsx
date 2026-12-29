import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { newMode } from '../../src/lib/dictation';

const paths = [
  '@tauri-apps/api/core', '@tauri-apps/api/event', '../../src/contexts/ConfigContext', '../../src/contexts/SettingsContext',
  '../../src/hooks/usePreferredMicrophone', '../../src/components/Dictation/Statistics', '../../src/components/Dictation/MicrophoneSettings',
  '../../src/components/ui/select',
];
const originals = await Promise.all(paths.map(async (path) => ({ ...await import(path) })));
const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
afterAll(() => { paths.forEach((path, index) => mock.module(path, () => originals[index])); });

let stored: any;
const Nothing = () => null;
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;
const replace = (index: number, parts: object) => mock.module(paths[index], () => ({ ...originals[index], ...parts }));
replace(0, {
  invoke: async (command: string, args?: any) => {
    if (command === 'get_dictation_overview') return structuredClone(stored);
    if (command === 'get_dictation_stats') return { words: 0, duration_ms: 0 };
    if (command === 'set_dictation_settings') Object.assign(stored, structuredClone(args));
  },
});
replace(1, { listen: async () => () => {} });
replace(2, { useConfig: () => ({ selectedDevices: {}, selectedLanguage: 'auto', transcriptModelConfig: { provider: 'parakeet', model: 'small' } }) });
replace(3, { useSettings: () => ({ openSettings: () => {} }) });
replace(4, { usePreferredMicrophone: () => null });
replace(5, { Statistics: Nothing });
replace(6, { MicrophoneSettings: Nothing });
// The lists are open, so that their lines can be seen
function Select({ children }: { value: string; onValueChange: (value: string) => void; children?: React.ReactNode }) { return <>{children}</>; }
replace(7, {
  Select, SelectContent: Pass, SelectValue: Nothing, SelectTrigger: ({ id }: { id: string }) => <i id={id} />,
  SelectItem: ({ value, disabled, children }: { value: string; disabled?: boolean; children: React.ReactNode }) => <option value={value} disabled={disabled}>{children}</option>,
});
const { DictationProvider } = await import('../../src/contexts/DictationContext');
const { DictationSettings } = await import('../../src/components/DictationSettings');
const { HomeSummary } = await import('../../src/app/_components/HomeSummary');

let view: ReactTestRenderer;
const show = (page: React.ReactElement) => act(async () => { view = create(<DictationProvider>{page}</DictationProvider>); });
const list = (id: string) => view.root.findAllByType(Select).find((select) => select.findAllByProps({ id }).length > 0)!;
const choose = (id: string, key: string) => act(async () => { list(id).props.onValueChange(key); });
const line = (id: string, key: string) => list(id).findAllByType('option').find(({ props }) => props.value === key)?.props;
const text = (children: React.ReactNode) => [children].flat().filter(Boolean).join('');
const home = async (settings: object, trusted = true) => {
  Object.assign(stored.settings, { push_to_talk: null, mouse_button: null, shortcut: null }, settings);
  stored.trusted = trusted;
  await show(<HomeSummary cards={[]} hasMicrophone onLanguage={() => {}} />);
  const column = view.root.findByProps({ title: 'Shortcuts of dictation', type: 'button' });
  const words = (node: any): string => (typeof node === 'string' ? node : node.children.map(words).join(' '));
  return words(column).replace(/\s+/g, ' ');
};

beforeEach(() => {
  Object.defineProperty(globalThis, 'window', { configurable: true, value: new EventTarget() });
  stored = {
    supported: true, trusted: true, sees_screen: false, vocabulary: [], modes: { active: 'a', modes: [newMode('voice_to_text', 'a')] },
    settings: { shortcut: 'alt+Space', push_to_talk: null, mouse_button: null, change_mode: null, answer: null, cancel: 'Escape', send: null, send_key: null, other_sound: 'pause', keep_model_seconds: 300, volume: 0.7 },
  };
});
afterEach(async () => {
  await act(async () => { view.unmount(); });
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow); else delete (globalThis as any).window;
});

test('a single key and a button of the mouse work side by side', async () => {
  await show(<DictationSettings />);
  await choose('push-to-talk', 'MetaRight');
  await choose('mouse-button', 'Mouse4');
  expect(stored.settings).toMatchObject({ push_to_talk: 'MetaRight', mouse_button: 'Mouse4' });
  expect(line('push-to-talk', 'Mouse4')).toBeUndefined();
  await choose('mouse-button', 'off');
  expect(stored.settings).toMatchObject({ push_to_talk: 'MetaRight', mouse_button: null });
});

test('the left keys are offered only twice', async () => {
  await show(<DictationSettings />);
  expect(text(line('push-to-talk', 'MetaLeft*2')!.children)).toBe('Left Command twice');
  expect(text(line('send-key', 'ControlLeft*2')!.children)).toBe('Left Control twice');
  expect(line('push-to-talk', 'MetaLeft')).toBeUndefined();
});

test('one key can end a dictation and, pressed twice, send it', async () => {
  stored.settings.send_key = 'MetaRight*2';
  await show(<DictationSettings />);
  await choose('push-to-talk', 'MetaRight');
  // Nothing was cleared, and the wait is explained
  expect(stored.settings).toMatchObject({ push_to_talk: 'MetaRight', send_key: 'MetaRight*2' });
  expect(JSON.stringify(view.toJSON())).toContain('a second one may follow');
});

test('a key that something else needs is named and cannot be chosen', async () => {
  Object.assign(stored.settings, { push_to_talk: 'Fn*2', send_key: 'MetaRight*2' });
  await show(<DictationSettings />);
  expect(line('push-to-talk', 'MetaRight*2')!.disabled).toBe(true);
  expect(text(line('push-to-talk', 'MetaRight*2')!.children)).toBe('Right Command twice (already used by sending a dictation)');
  expect(text(line('send-key', 'Fn*2')!.children)).toBe('Fn twice (already used by dictation)');
  expect(line('send-key', 'MetaRight*2')!.disabled).toBe(false);
});

test('arrows and numbers are promised only for keys that can be held', async () => {
  const about = 'arrows and numbers choose too';
  stored.settings.change_mode = 'alt+shift+KeyK';
  await show(<DictationSettings />);
  expect(JSON.stringify(view.toJSON())).toContain(about);
  await act(async () => { view.unmount(); });
  stored.settings.change_mode = 'F5';
  await show(<DictationSettings />);
  expect(JSON.stringify(view.toJSON())).not.toContain(about);
});

test('Home shows the keys that dictate', async () => {
  expect(await home({ shortcut: 'alt+Space' })).toBe('Dictate Press ⌥ Space');
  expect(await home({ shortcut: 'alt+Space', push_to_talk: 'MetaRight' })).toBe('Dictate Hold right ⌘');
  // macOS does not let Meetily hear a single key yet
  expect(await home({ shortcut: 'alt+Space', push_to_talk: 'MetaRight' }, false)).toBe('Dictate Press ⌥ Space');
  expect(await home({ push_to_talk: 'Fn*2' })).toBe('Dictate Press fn ×2');
  expect(await home({ mouse_button: 'Mouse3' })).toBe('Dictate Press middle button');
  expect(await home({})).toBe('Dictate Choose a shortcut');
});
