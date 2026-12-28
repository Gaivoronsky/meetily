import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originalCore = { ...await import('@tauri-apps/api/core') };
const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
afterAll(() => { mock.module('@tauri-apps/api/core', () => originalCore); });

type Settings = { supported: boolean; enabled: boolean; muted: Array<{ id: string; name: string }>; open_at_login: boolean };
let settings: Settings;
const invoke = mock(async (command: string, args?: Record<string, unknown>): Promise<unknown> => {
  if (command === 'get_call_settings') {
    if (!settings) throw 'Application data is unavailable';
    return structuredClone(settings);
  }
  if (command === 'set_call_offers') settings.enabled = args!.enabled as boolean;
  if (command === 'unmute_call_app') settings.muted = settings.muted.filter(({ id }) => id !== args!.id);
  return null;
});
mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
const { CallSettings } = await import('../../src/components/CallSettings');

let view: ReactTestRenderer;
const text = () => JSON.stringify(view.toJSON());
const offers = () => view.root.findByProps({ id: 'offer-calls', role: 'switch' }).props;
const show = () => act(async () => { view = create(<CallSettings />); });
beforeEach(() => {
  settings = { supported: true, enabled: false, muted: [{ id: 'us.zoom.xos', name: 'Zoom' }], open_at_login: false };
  Object.defineProperty(globalThis, 'window', { configurable: true, value: new EventTarget() });
});
afterEach(async () => {
  await act(async () => view.unmount());
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow);
  else Reflect.deleteProperty(globalThis, 'window');
});

test('offers can be turned on, and a muted app offered again', async () => {
  await show();
  expect(offers()['aria-checked']).toBe(false);
  expect(text()).not.toContain('Never offered');
  await act(async () => { view.root.findByProps({ id: 'offer-calls' }).props.onCheckedChange(true); });
  expect(offers()['aria-checked']).toBe(true);
  await act(async () => { view.root.findAllByProps({ title: 'Offer calls in Zoom again' })[0].props.onClick(); });
  expect(settings.muted).toEqual([]);
  expect(text()).not.toContain('Never offered');
});

test('an app muted on the card appears when the user returns', async () => {
  settings = { ...settings, enabled: true, muted: [] };
  await show();
  settings.muted = [{ id: 'com.google.Chrome', name: 'Google Chrome' }];
  await act(async () => { window.dispatchEvent(new Event('focus')); });
  expect(text()).toContain('Google Chrome');
});

test('an old macOS cannot turn offers on', async () => {
  settings.supported = false;
  await show();
  expect(offers().disabled).toBe(true);
  expect(text()).toContain('macOS 14.2');
});

test('settings that could not be loaded can be loaded again', async () => {
  const saved = settings;
  settings = null as unknown as Settings;
  await show();
  expect(text()).toContain('Application data is unavailable');
  settings = saved;
  await act(async () => { view.root.findByType('button').props.onClick(); });
  expect(offers()['aria-checked']).toBe(false);
  expect(text()).not.toContain('Application data is unavailable');
});
