import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const modules = ['@tauri-apps/api/core', '@tauri-apps/api/event', '../../src/hooks/usePlatform', '../../src/contexts/RecordingStateContext', '../../src/contexts/ConfigContext'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
afterAll(() => { modules.forEach((name, index) => mock.module(name, () => originals[index])); });

const { RecordingStatus } = originals[3] as typeof import('../../src/contexts/RecordingStateContext');
/** What Tandem was told last. Nothing: not a word */
let told: string[] | undefined;
mock.module(modules[0], () => ({ ...originals[0], invoke: async (command: string, args?: { work: string[] }) => {
  if (command === 'set_unfinished') told = args!.work;
  return false;
} }));
mock.module(modules[1], () => ({ ...originals[1], listen: async () => () => {} }));
let platform: string;
mock.module(modules[2], () => ({ ...originals[2], usePlatform: () => platform }));
let status: string;
mock.module(modules[3], () => ({ ...originals[3], useRecordingState: () => ({ status, isRecording: status === RecordingStatus.RECORDING }) }));
mock.module(modules[4], () => ({ ...originals[4], useConfig: () => ({ companyAfterRecording: null, identifySpeakersAfterRecording: true, setIdentifySpeakersAfterRecording() {} }) }));
const { useUnfinished } = await import('../../src/hooks/useUnfinished');
const { SpeakerQueueProvider, useSpeakerQueue } = await import('../../src/contexts/SpeakerQueueContext');

let view: ReactTestRenderer;
const draw = (element: React.ReactElement) => act(async () => {
  if (view) view.update(element); else view = create(element);
});
const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
beforeEach(() => {
  Object.defineProperty(globalThis, 'window', { configurable: true, writable: true, value: new EventTarget() });
  [told, platform, status] = [undefined, 'macos', RecordingStatus.IDLE];
  view = undefined!;
});
afterEach(async () => {
  await act(async () => view.unmount());
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow); else Reflect.deleteProperty(globalThis, 'window');
});

test('what the page would lose is told until it is over', async () => {
  function Page({ isSaving = false, isOpening = false, isChanged = false }) {
    useUnfinished('meeting', isSaving);
    useUnfinished('meeting', isOpening);
    useUnfinished('summary', isChanged);
    return null;
  }
  await draw(<Page />);
  expect(told).toBeUndefined();
  await draw(<Page isSaving isOpening />);
  expect(told).toEqual(['meeting']);
  // One of two is over
  await draw(<Page isOpening isChanged />);
  expect(told).toEqual(['meeting', 'summary']);
  await draw(<Page isChanged />);
  expect(told).toEqual(['summary']);
  // The page closes
  await draw(<div />);
  expect(told).toEqual([]);
  // Nobody waits for it on other systems
  [told, platform] = [undefined, 'linux'];
  await draw(<Page isChanged />);
  expect(told).toBeUndefined();
});

test('a meeting is not finished before its text and its speakers are', async () => {
  let queue: ReturnType<typeof useSpeakerQueue>;
  function Probe() { queue = useSpeakerQueue(); return null; }
  const become = (next: string) => { status = next; return draw(<SpeakerQueueProvider><Probe /></SpeakerQueueProvider>); };
  await become(RecordingStatus.RECORDING);
  expect(told).toBeUndefined();
  // The page of the meeting opens two seconds later
  await become(RecordingStatus.COMPLETED);
  expect(told).toEqual(['meeting']);
  await act(async () => { queue!.add({ meetingId: 'a', title: '', folderPath: '/a', provider: 'whisper', model: 'small', language: null }); });
  await become(RecordingStatus.IDLE);
  expect(told).toEqual(['meeting']);
  await act(async () => { queue!.handleFinished('a', null); });
  expect(told).toEqual([]);
});
