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

interface Settings { sound: boolean; notification_preferences: Record<string, unknown> }
let saved: Settings | null;
let failToSave: boolean;
const update = mock(async (_settings: Settings) => { if (failToSave) throw 'Disk is full'; });
const closeSettings = mock(() => {});
const showError = mock((_title: string, _options?: unknown) => {});

// Loads as the real one: nothing is known at first
function useConfig() {
  const [settings, setSettings] = React.useState<Settings | null>(null);
  const loadPreferences = React.useCallback(async () => { await null; setSettings(saved); }, []);
  const updateNotificationSettings = React.useCallback(async (next: Settings) => { await update(next); setSettings(next); }, []);
  return {
    notificationSettings: settings, storageLocations: { recordings: '/rec', database: '/data', models: '/data/models' },
    isLoadingPreferences: false, loadPreferences, updateNotificationSettings, setSelectedDevices: () => {},
  };
}
mock.module('../../src/contexts/ConfigContext', () => ({ useConfig }));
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
const notifications = () => view.root.findByProps({ id: 'notifications', role: 'switch' }).props;
const turn = (enabled: boolean) => act(async () => { view.root.findByProps({ id: 'notifications' }).props.onCheckedChange(enabled); });
const checked = (id: string) => view.root.findByProps({ id, role: 'switch' }).props['aria-checked'];
const switchTo = (id: string, enabled: boolean) => act(async () => { view.root.findByProps({ id }).props.onCheckedChange(enabled); });
const show = (dictation: object | null = null) => act(async () => {
  view = create(<DictationContext.Provider value={dictation as any}><ApplicationSettings /></DictationContext.Provider>);
});
beforeEach(() => {
  saved = { sound: true, notification_preferences: { show_recording_started: false, show_recording_stopped: false, meeting_reminder_minutes: [15] } };
  failToSave = false;
  failure = null;
  opensAtLogin = false;
  recording = { auto_save: true, preferred_mic_device: 'USB Mic', preferred_system_device: null };
  platform = 'macos';
  Object.defineProperty(globalThis, 'window', { configurable: true, value: Object.assign(new EventTarget(), { setTimeout, clearTimeout }) });
  for (const call of [update, closeSettings, showError]) call.mockClear();
});
afterEach(async () => { await act(async () => { view.unmount(); }); });

test('opening the settings shows what is saved and saves nothing', async () => {
  await show();
  expect(notifications()['aria-checked']).toBe(false);
  expect(update).not.toHaveBeenCalled();
});

test('notifications change both messages and keep the other settings', async () => {
  await show();
  await turn(true);
  expect(update).toHaveBeenCalledTimes(1);
  expect(update).toHaveBeenLastCalledWith({
    sound: true,
    notification_preferences: { show_recording_started: true, show_recording_stopped: true, meeting_reminder_minutes: [15] },
  });
  expect(notifications()['aria-checked']).toBe(true);
});

test('the switch does not move if the choice cannot be saved', async () => {
  await show();
  failToSave = true;
  await turn(true);
  expect(notifications()['aria-checked']).toBe(false);
  expect(showError).toHaveBeenCalledTimes(1);
});

test('notifications that could not be loaded cannot be changed', async () => {
  saved = null;
  await show();
  expect(notifications().disabled).toBe(true);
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
  for (const [command, id, other] of [['get_call_settings', 'open-at-login', 'keep-screen-on'], ['get_recording_preferences', 'keep-screen-on', 'open-at-login']]) {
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
