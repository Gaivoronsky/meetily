import React from 'react';
import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originalCore = { ...await import('@tauri-apps/api/core') };
const originalToast = { ...await import('sonner') };
const originals = (['navigator', 'ClipboardItem'] as const).map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const);
afterAll(() => {
  mock.module('@tauri-apps/api/core', () => originalCore);
  mock.module('sonner', () => originalToast);
  originals.forEach(([name, value]) => { if (value) Object.defineProperty(globalThis, name, value); else Reflect.deleteProperty(globalThis, name); });
});

let failure: string | null;
const invoke = mock(async (command: string, _args?: unknown): Promise<unknown> => {
  if (command === 'get_dictation_pictures') return [btoa('first'), btoa('\x89PNG')];
  if (failure) throw failure;
  return null;
});
const showError = mock((_title: string, _options?: unknown) => {});
mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
mock.module('sonner', () => ({ ...originalToast, toast: { error: showError } }));
const { Pictures } = await import('../../src/components/Dictation/Pictures');

let written: any[];
let view: ReactTestRenderer;
const click = (title: string) => act(async () => { view.root.findAll((node) => node.type === 'button' && node.props.title === title)[0].props.onClick(); });
beforeEach(async () => {
  failure = null;
  written = [];
  showError.mockClear();
  // Never the clipboard of this computer
  Object.defineProperty(globalThis, 'navigator', { configurable: true, value: { clipboard: { write: async (items: any[]) => { if (failure) throw failure; written = items; } } } });
  Object.defineProperty(globalThis, 'ClipboardItem', { configurable: true, value: class { constructor(public contents: Record<string, Blob>) {} } });
  await act(async () => { view = create(<Pictures id="a" />); });
});

test('a picture is copied as a picture', async () => {
  await click('Copy image 2');
  const blob: Blob = written[0].contents['image/png'];
  expect(blob.type).toBe('image/png');
  expect(Array.from(new Uint8Array(await blob.arrayBuffer()))).toEqual([0x89, 0x50, 0x4e, 0x47]);
});

test('its file is shown by its number', async () => {
  await click('Show image 1 in the Finder');
  expect(invoke).toHaveBeenLastCalledWith('show_dictation_picture', { id: 'a', number: 1 });
});

test('a failure is told', async () => {
  failure = 'This picture is gone.';
  await click('Copy image 1');
  await click('Show image 1 in the Finder');
  expect(showError.mock.calls.map(([title]) => title)).toEqual(['Could not copy the picture', 'Could not show the picture']);
});
