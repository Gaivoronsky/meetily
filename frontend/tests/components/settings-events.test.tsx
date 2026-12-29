import React from 'react';
import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create } from 'react-test-renderer';

const modules = ['@tauri-apps/api/event', 'next/navigation', '../../src/components/Sidebar/SidebarProvider'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
afterAll(() => { modules.forEach((name, index) => mock.module(name, () => originals[index])); });

const handlers = new Map<string, (event: { payload: unknown }) => void>();
const emit = (name: string, payload: unknown = null) => act(async () => { handlers.get(name)!({ payload }); });
const push = mock((_url: string) => {});
const start = mock(() => {});
mock.module('@tauri-apps/api/event', () => ({
  ...originals[0],
  listen: async (name: string, handler: (event: { payload: unknown }) => void) => {
    handlers.set(name, handler);
    return () => { handlers.delete(name); };
  },
}));
mock.module('next/navigation', () => ({ ...originals[1], usePathname: () => '/meetings', useRouter: () => ({ push }) }));
mock.module('../../src/components/Sidebar/SidebarProvider', () => ({ ...originals[2], useSidebar: () => ({ handleRecordingToggle: start }) }));
const { SettingsProvider, useSettings } = await import('../../src/contexts/SettingsContext');
const { RecordingRequestListener } = await import('../../src/components/RecordingRequestListener');

let section: string | null;
function Section() {
  section = useSettings().section;
  return null;
}
beforeEach(async () => {
  push.mockClear();
  start.mockClear();
  await act(async () => { create(<SettingsProvider><RecordingRequestListener /><Section /></SettingsProvider>); });
});

test('the menu bar opens the general settings, the recording window its own', async () => {
  await emit('open-settings');
  expect(section).toBe('general');
  await emit('open-settings', 'recording');
  expect(section).toBe('recording');
  await emit('open-settings', '');
  expect(section).toBe('general');
});

test('the list of meetings opens instead of the settings', async () => {
  await emit('open-settings');
  await emit('open-meetings');
  expect(section).toBeNull();
  expect(push.mock.calls).toEqual([['/meetings']]);
  expect(start).not.toHaveBeenCalled();
});

test('the menu bar opens the dictations and the help', async () => {
  await emit('open-settings');
  await emit('open-help');
  expect(section).toBeNull();
  await emit('open-help', 'report');
  await emit('open-dictations');
  expect(push.mock.calls).toEqual([['/feedback'], ['/feedback?part=report'], ['/dictations']]);
});
