import React from 'react';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create } from 'react-test-renderer';
import { ALL_SECTIONS } from '../../src/components/Settings/sections';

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

test('the menu bar opens the first section, the recording window its own', async () => {
  await emit('open-settings');
  expect(section).toBe('appearance');
  await emit('open-settings', 'shortcuts');
  expect(section).toBe('shortcuts');
  await emit('open-settings', '');
  expect(section).toBe('appearance');
});

test('a section of an earlier version leads to its settings, and an unknown one to the first', async () => {
  for (const [name, now] of [['general', 'application'], ['dictation', 'shortcuts'], ['recording', 'recording'], ['beta', 'other'], ['nothing', 'appearance']]) {
    await emit('open-settings', name);
    expect([name, section]).toEqual([name, now]);
  }
});

test('Rust asks only for sections that exist', () => {
  const controller = readFileSync(join(import.meta.dir, '../../src-tauri/src/recording_window/controller.rs'), 'utf8');
  const asked = [...controller.matchAll(/emit\("open-settings", (.*)\);/g)].flatMap(([, payload]) => [...payload.matchAll(/"(.+?)"/g)].map(([, name]) => name));
  expect(asked).toEqual(['shortcuts', 'appearance', 'transcription']);
  for (const name of asked) expect(ALL_SECTIONS.map(({ id }) => id as string)).toContain(name);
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
