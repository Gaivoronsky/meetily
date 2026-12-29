import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originalCore = { ...await import('@tauri-apps/api/core') };
const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
afterAll(() => { mock.module('@tauri-apps/api/core', () => originalCore); });

let state: Record<string, boolean>;
const invoke = mock(async (command: string, args?: any): Promise<unknown> => {
  if (command === 'set_calendar_settings') Object.assign(state, args.settings);
  return command === 'get_calendar_settings' ? { ...state } : null;
});
mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
const { CalendarSettings } = await import('../../src/components/CalendarSettings');

let view: ReactTestRenderer;
const text = () => JSON.stringify(view.toJSON());
const toggle = (id: string) => view.root.findAll(({ props }) => props.id === id && !!props.onCheckedChange)[0].props;
beforeEach(async () => {
  state = { supported: true, denied: false, reminds: true, shows_next: false, names_recordings: false };
  Object.defineProperty(globalThis, 'window', { configurable: true, value: new EventTarget() });
  await act(async () => { view = create(<CalendarSettings />); });
});
afterEach(async () => {
  await act(async () => view.unmount());
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow);
  else Reflect.deleteProperty(globalThis, 'window');
});

test('titles and names are off at first, and the page says where they go', async () => {
  expect(toggle('calendar-names').checked).toBe(false);
  expect(text()).toContain('Nothing of them is stored or sent');
  expect(text()).toContain('go to the model that writes the summary');
  await act(async () => { toggle('calendar-names').onCheckedChange(true); });
  expect(invoke).toHaveBeenCalledWith('set_calendar_settings', { settings: { reminds: true, shows_next: false, names_recordings: true } });
  expect(text()).not.toContain('Nothing of them is stored or sent');
  expect(text()).toContain('leave this Mac');
});

test('another switch leaves them as they are', async () => {
  state.names_recordings = true;
  await act(async () => { window.dispatchEvent(new Event('focus')); });
  await act(async () => { toggle('calendar-reminds').onCheckedChange(false); });
  expect(state).toMatchObject({ reminds: false, names_recordings: true });
});
