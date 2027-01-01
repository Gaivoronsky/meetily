import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originals = await Promise.all([
  '../../src/contexts/ConfigContext', '../../src/contexts/SettingsContext', 'next/link', 'sonner',
  '@tauri-apps/api/core', '@tauri-apps/api/event', '../../src/hooks/usePlatform', '../../src/components/ConfirmationModel/confirmation-modal',
].map(async (path) => [path, { ...await import(path) }] as const));
const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
afterAll(() => {
  for (const [path, exports] of originals) mock.module(path, () => exports);
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow); else Reflect.deleteProperty(globalThis, 'window');
});

let shown: { enabled: boolean; denied: boolean };
let failToSave: boolean;
/** What the user answers to macOS, and until then it waits */
let answer: Promise<boolean>;
const switchNotifications = mock(async (enabled: boolean) => {
  if (failToSave) throw 'Disk is full';
  shown.enabled = enabled;
  if (enabled) shown.denied = !await answer;
});
const closeSettings = mock(() => {});
const showError = mock((_title: string, _options?: unknown) => {});

const config = {
  storageLocations: { recordings: '/rec', database: '/data', models: '/data/models' },
  isLoadingPreferences: false, loadPreferences: async () => {}, setSelectedDevices: () => {},
};
mock.module('../../src/contexts/ConfigContext', () => ({ useConfig: () => config }));
mock.module('../../src/contexts/SettingsContext', () => ({ useSettings: () => ({ closeSettings }) }));
mock.module('next/link', () => ({ default: (props: React.ComponentProps<'a'>) => <a {...props} /> }));
mock.module('sonner', () => ({ toast: { error: showError } }));
let failure: string | null;
let opensAtLogin: boolean;
let recording: Record<string, unknown>;
mock.module('@tauri-apps/api/core', () => ({
  invoke: async (command: string, args?: any) => {
    if (command === failure) throw 'Disk is gone';
    if (command === 'get_updates') return null;
    if (command === 'get_call_settings') return { open_at_login: opensAtLogin };
    if (command === 'set_open_at_login') opensAtLogin = args.enabled;
    if (command === 'get_notification_settings') return { ...shown };
    if (command === 'set_notification_settings') return switchNotifications(args.enabled);
    if (command === 'get_recording_preferences') return structuredClone(recording);
    if (command === 'set_recording_preferences') recording = args.preferences;
  },
}));
mock.module('@tauri-apps/api/event', () => ({ listen: async () => () => {} }));
let platform = 'macos';
mock.module('../../src/hooks/usePlatform', () => ({ usePlatform: () => platform }));
const ConfirmationModal = (_props: { isOpen: boolean; text: string; onConfirm: () => void }) => null;
mock.module('../../src/components/ConfirmationModel/confirmation-modal', () => ({ ConfirmationModal }));
const { ApplicationSettings } = await import('../../src/components/Settings/ApplicationSettings');
const { DictationContext } = await import('../../src/contexts/DictationContext');

let view: ReactTestRenderer;
const text = () => JSON.stringify(view.toJSON());
const checked = (id: string) => view.root.findByProps({ id, role: 'switch' }).props['aria-checked'];
const switchTo = (id: string, enabled: boolean) => act(async () => { view.root.findByProps({ id }).props.onCheckedChange(enabled); });
const show = (dictation: object | null = null) => act(async () => {
  view = create(<DictationContext.Provider value={dictation as any}><ApplicationSettings /></DictationContext.Provider>);
});
beforeEach(() => {
  shown = { enabled: false, denied: false };
  answer = Promise.resolve(true);
  failToSave = false;
  failure = null;
  opensAtLogin = false;
  recording = { auto_save: true, preferred_mic_device: 'USB Mic', preferred_system_device: null };
  platform = 'macos';
  Object.defineProperty(globalThis, 'window', { configurable: true, value: Object.assign(new EventTarget(), { setTimeout, clearTimeout }) });
  for (const call of [switchNotifications, closeSettings, showError]) call.mockClear();
});
afterEach(async () => { await act(async () => { view.unmount(); }); });

test('notifications are off at first, and opening the settings neither saves nor asks', async () => {
  await show();
  expect(checked('notifications')).toBe(false);
  expect(text()).toContain('When a recording starts and when it ends.');
  expect(switchNotifications).not.toHaveBeenCalled();
  await switchTo('notifications', true);
  await switchTo('notifications', false);
  expect(switchNotifications.mock.calls).toEqual([[true], [false]]);
  expect([shown.enabled, checked('notifications')]).toEqual([false, false]);
});

test('the switch does not wait for the answer to macOS, and a refusal says where to allow them', async () => {
  let reply = (_isAllowed: boolean) => {};
  answer = new Promise((resolve) => { reply = resolve; });
  await show();
  await switchTo('notifications', true);
  expect(checked('notifications')).toBe(true);
  expect(text()).not.toContain('System Settings');
  await act(async () => { reply(false); });
  expect(checked('notifications')).toBe(true);
  expect(text()).toContain('Allow Tandem in System Settings, Notifications.');
  // The user comes back from there
  shown.denied = false;
  await act(async () => { window.dispatchEvent(new Event('focus')); });
  expect(text()).not.toContain('System Settings');
});

test('nobody has to allow what is switched off', async () => {
  shown.denied = true;
  await show();
  expect(text()).not.toContain('System Settings');
});

test('the switch goes back if the choice cannot be saved', async () => {
  await show();
  failToSave = true;
  await switchTo('notifications', true);
  expect(checked('notifications')).toBe(false);
  expect(showError.mock.calls).toEqual([['Could not change the setting', { description: 'Disk is full' }]]);
});

test('Tandem opens at login only if the user wants it', async () => {
  await show();
  expect(checked('open-at-login')).toBe(false);
  await switchTo('open-at-login', true);
  expect([opensAtLogin, checked('open-at-login')]).toEqual([true, true]);
});

test('the screen stays on only if the user wants it, and only macOS can do that', async () => {
  await show();
  expect(checked('keep-screen-on')).toBe(false);
  await switchTo('keep-screen-on', true);
  expect(recording).toEqual({ keep_screen_on: true, auto_save: true, preferred_mic_device: 'USB Mic', preferred_system_device: null });
  await act(async () => { view.unmount(); });
  platform = 'linux';
  await show();
  expect(view.root.findAllByProps({ id: 'keep-screen-on' })).toHaveLength(0);
});

test('what cannot be loaded says so, and the rest still works', async () => {
  for (const [command, id, other] of [
    ['get_call_settings', 'open-at-login', 'keep-screen-on'], ['get_recording_preferences', 'keep-screen-on', 'open-at-login'],
    ['get_notification_settings', 'notifications', 'open-at-login'],
  ]) {
    failure = command;
    await show();
    expect(JSON.stringify(view.toJSON())).toContain('Disk is gone');
    expect(view.root.findAllByProps({ id })).toHaveLength(0);
    failure = null;
    await act(async () => { view.root.findAll((node) => node.type === 'button' && node.props.children === 'Try again')[0].props.onClick(); });
    expect([checked(id), checked(other)]).toEqual([false, false]);
    await act(async () => { view.unmount(); });
  }
  await show({ overview: null, error: 'Broken file', reload: () => {} });
  expect(JSON.stringify(view.toJSON())).toContain('Broken file');
});

test('dictations are deleted by age only after a question', async () => {
  const changeSettings = mock((_choice: object) => {});
  await show({ overview: { supported: true, settings: { keep_days: 30, shows_in_dock: false } }, changeSettings });
  const choose = (days: string) => act(async () => { view.root.findAll(({ props }) => props.value === '30' && props.onValueChange)[0].props.onValueChange(days); });
  const question = () => view.root.findByType(ConfirmationModal).props;
  await choose('7');
  expect(changeSettings).not.toHaveBeenCalled();
  expect(question()).toMatchObject({ isOpen: true, text: expect.stringContaining('older than 1 week') });
  await act(async () => { question().onConfirm(); });
  expect(changeSettings.mock.calls).toEqual([[{ keep_days: 7 }]]);
  expect(question().isOpen).toBe(false);
  // Nothing is deleted then
  await choose('365');
  await choose('0');
  expect(changeSettings.mock.calls.slice(1)).toEqual([[{ keep_days: 365 }], [{ keep_days: null }]]);
});

test('the privacy policy opens in the help, without the settings in front of it', async () => {
  await show();
  const link = view.root.findByType('a');
  expect(link.props.href).toBe('/feedback?topic=PRIVACY_POLICY');
  await act(async () => { link.props.onClick(); });
  expect(closeSettings).toHaveBeenCalledTimes(1);
});
