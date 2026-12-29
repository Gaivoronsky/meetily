import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { renderToStaticMarkup } from 'react-dom/server';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const modules = ['@tauri-apps/api/core', '@tauri-apps/api/event', 'sonner'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
afterAll(() => { modules.forEach((name, index) => mock.module(name, () => originals[index])); });

let damaged: Array<{ file: string; kept_as: string; is_restored?: boolean }>;
const events = new Map<string, () => void>();
const warn = mock((_title: string, _options: { description: React.ReactElement; duration: number }) => {});
mock.module('@tauri-apps/api/core', () => ({
  ...originals[0],
  invoke: async (command: string) => {
    if (command !== 'take_damaged_settings') throw new Error(`Unexpected command: ${command}`);
    return damaged.splice(0);
  },
}));
mock.module('@tauri-apps/api/event', () => ({
  ...originals[1],
  listen: async (name: string, handler: () => void) => {
    events.set(name, handler);
    return () => { events.delete(name); };
  },
}));
mock.module('sonner', () => ({ ...originals[2], toast: { warning: warn } }));
const { DamagedSettings } = await import('../../src/components/DamagedSettings');

let view: ReactTestRenderer;
const open = () => act(async () => { view = create(<DamagedSettings />); });
const described = (call: number) => renderToStaticMarkup(warn.mock.calls[call][1].description);

beforeEach(() => {
  damaged = [];
  warn.mockClear();
});
afterEach(async () => {
  await act(async () => view.unmount());
});

test('damaged settings are told once, with the place of their files', async () => {
  damaged = [
    { file: 'claude-access.json', kept_as: '~/data/claude-access.json.damaged' },
    { file: 'another.json', kept_as: '~/data/another.json.damaged' },
  ];
  await open();
  expect(warn).toHaveBeenCalledTimes(1);
  expect(warn.mock.calls[0][1].duration).toBe(Infinity);
  expect(described(0)).toContain('What Claude may read, which is nothing now');
  expect(described(0)).toContain('~/data/claude-access.json.damaged');
  // A file without a name of its own
  expect(described(0)).toContain('another.json');

  await act(async () => { events.get('damaged-settings')!(); });
  expect(warn).toHaveBeenCalledTimes(1);
});

test('the message says that the audio of recordings is saved again', async () => {
  damaged = [{ file: 'recording_preferences.json', kept_as: '~/data/recording_preferences.json.damaged' }];
  await open();
  expect(described(0)).toContain('saving of the audio, which is on now');
});

test('settings that came back in an earlier state are not called defaults', async () => {
  damaged = [{ file: 'recording-window.json', kept_as: '~/data/recording-window.json.damaged', is_restored: true }];
  await open();
  expect(warn.mock.calls[0][0]).toBe('Some settings may be older now');
  expect(described(0)).toContain('Recording window, as before its last change');
  damaged = [{ file: 'calendar.json', kept_as: '~/data/calendar.json.damaged', is_restored: false }, ...damaged];
  await act(async () => { events.get('damaged-settings')!(); });
  expect(warn.mock.calls[1][0]).toBe('Some settings are back to their defaults');
  expect(described(1)).not.toContain('as before');
});

test('a file that is damaged later is told too, and nothing is said without one', async () => {
  await open();
  expect(warn).not.toHaveBeenCalled();
  damaged = [{ file: 'calendar.json', kept_as: '~/data/calendar.json.damaged' }];
  await act(async () => { events.get('damaged-settings')!(); });
  expect(described(0)).toContain('Calendar, which is off now');
});
