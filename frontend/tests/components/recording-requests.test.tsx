import React from 'react';
import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const modules = [
  '@tauri-apps/api/core',
  'next/navigation',
  'sonner',
  '../../src/contexts/RecordingStateContext',
  '../../src/lib/analytics',
];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
const originalGlobals = { window: globalThis.window, document: globalThis.document, sessionStorage: globalThis.sessionStorage };
afterAll(() => {
  modules.forEach((name, index) => mock.module(name, () => originals[index]));
  Object.assign(globalThis, originalGlobals);
});

const { RecordingStatus } = originals[3] as typeof import('../../src/contexts/RecordingStateContext');
const recording = { isRecording: false, status: RecordingStatus.IDLE };
let pathname = '/';
const push = mock((_url: string) => {});
const info = mock((_text: string) => {});
const start = mock((_event: { type: string }) => true);
const flags = new Map<string, string>();

mock.module('@tauri-apps/api/core', () => ({ ...originals[0], invoke: async () => [] }));
mock.module('next/navigation', () => ({ ...originals[1], usePathname: () => pathname, useRouter: () => ({ push }) }));
mock.module('sonner', () => ({ ...originals[2], toast: { info } }));
mock.module('../../src/contexts/RecordingStateContext', () => ({ ...originals[3], useRecordingState: () => recording }));
mock.module('../../src/lib/analytics', () => ({ default: { trackButtonClick() {}, trackBackendConnection() {} } }));
Object.assign(globalThis, {
  window: { dispatchEvent: start },
  document: { visibilityState: 'visible', addEventListener() {}, removeEventListener() {} },
  sessionStorage: { setItem: (key: string, value: string) => { flags.set(key, value); } },
});
const { SidebarProvider, useSidebar } = await import('../../src/components/Sidebar/SidebarProvider');

let view: ReactTestRenderer;
let request: () => void;
function Requests() {
  request = useSidebar().handleRecordingToggle;
  return null;
}
const page = () => <SidebarProvider><Requests /></SidebarProvider>;
const become = async (state: Partial<typeof recording>) => {
  Object.assign(recording, state);
  await act(async () => { view.update(page()); });
};
const ask = () => act(async () => { request(); });

beforeEach(async () => {
  for (const spy of [push, info, start]) spy.mockClear();
  flags.clear();
  pathname = '/';
  Object.assign(recording, { isRecording: false, status: RecordingStatus.IDLE });
  await act(async () => { view = create(page()); });
});

test('a recording asked for while the last one is saved starts once, when that is done', async () => {
  // STOPPING comes before the recording ends
  await become({ isRecording: true, status: RecordingStatus.STOPPING });
  await ask();
  await become({ isRecording: false, status: RecordingStatus.PROCESSING_TRANSCRIPTS });
  await ask();
  await become({ status: RecordingStatus.SAVING });
  await become({ status: RecordingStatus.COMPLETED });
  expect(push).not.toHaveBeenCalled();
  expect(info).toHaveBeenCalledTimes(1);
  // Home starts it from this mark as soon as it can, see useRecordingStart
  expect(flags.get('autoStartRecording')).toBe('true');
  await become({ status: RecordingStatus.IDLE });
  // Home is also where a failed start is explained
  expect(push.mock.calls).toEqual([['/']]);
  await become({ status: RecordingStatus.STARTING });
  await become({ isRecording: true, status: RecordingStatus.RECORDING });
  await become({ status: RecordingStatus.STOPPING });
  await become({ isRecording: false, status: RecordingStatus.IDLE });
  expect(push).toHaveBeenCalledTimes(1);
  expect(start).not.toHaveBeenCalled();
});

test('without a recording it starts at once', async () => {
  await ask();
  expect(start.mock.calls[0][0].type).toBe('start-recording-from-sidebar');
  expect(push).not.toHaveBeenCalled();
});

test('it also starts if the last one could not be saved, from any page', async () => {
  pathname = '/meetings';
  await become({ status: RecordingStatus.SAVING });
  await ask();
  await become({ status: RecordingStatus.ERROR });
  expect(flags.get('autoStartRecording')).toBe('true');
  expect(push.mock.calls).toEqual([['/']]);
});

test('a second request during a start or a recording does nothing', async () => {
  await become({ status: RecordingStatus.STARTING });
  await ask();
  await become({ isRecording: true, status: RecordingStatus.RECORDING });
  await ask();
  expect(start).not.toHaveBeenCalled();
  expect(push).not.toHaveBeenCalled();
});
