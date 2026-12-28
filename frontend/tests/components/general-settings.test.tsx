import React from 'react';
import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originals = await Promise.all([
  '../../src/contexts/ConfigContext', '../../src/components/AnalyticsConsentSwitch', '../../src/lib/analytics', 'sonner',
].map(async (path) => [path, { ...await import(path) }] as const));
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });

interface Settings { sound: boolean; notification_preferences: Record<string, unknown> }
let saved: Settings | null;
let failToSave: boolean;
const update = mock(async (_settings: Settings) => { if (failToSave) throw 'Disk is full'; });
const track = mock(async (_event: string, _properties?: unknown) => {});
const showError = mock((_title: string, _options?: unknown) => {});

// Loads as the real one: nothing is known at first
function useConfig() {
  const [settings, setSettings] = React.useState<Settings | null>(null);
  const loadPreferences = React.useCallback(async () => { await null; setSettings(saved); }, []);
  const updateNotificationSettings = React.useCallback(async (next: Settings) => { await update(next); setSettings(next); }, []);
  return {
    notificationSettings: settings, storageLocations: { recordings: '/rec', database: '/data', models: '/data/models' },
    isLoadingPreferences: false, loadPreferences, updateNotificationSettings,
  };
}
mock.module('../../src/contexts/ConfigContext', () => ({ useConfig }));
mock.module('../../src/components/AnalyticsConsentSwitch', () => ({ default: () => null }));
mock.module('../../src/lib/analytics', () => ({ default: { track } }));
mock.module('sonner', () => ({ toast: { error: showError } }));
const { PreferenceSettings } = await import('../../src/components/PreferenceSettings');

let view: ReactTestRenderer;
const notifications = () => view.root.findByProps({ id: 'notifications', role: 'switch' }).props;
const turn = (enabled: boolean) => act(async () => { view.root.findByProps({ id: 'notifications' }).props.onCheckedChange(enabled); });
const show = () => act(async () => { view = create(<PreferenceSettings />); });
beforeEach(() => {
  saved = { sound: true, notification_preferences: { show_recording_started: false, show_recording_stopped: false, meeting_reminder_minutes: [15] } };
  failToSave = false;
  for (const call of [update, track, showError]) call.mockClear();
});

test('opening the settings shows what is saved and saves nothing', async () => {
  await show();
  expect(notifications()['aria-checked']).toBe(false);
  expect(update).not.toHaveBeenCalled();
  expect(track.mock.calls).toEqual([['preferences_viewed', { notifications_enabled: 'false' }]]);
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
  expect(track).toHaveBeenLastCalledWith('notification_settings_changed', { notifications_enabled: 'true' });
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
