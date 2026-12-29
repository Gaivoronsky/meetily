import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const modules = ['@tauri-apps/api/core', 'next/navigation', '../../src/contexts/ConfigContext'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
const originalStorage = Object.getOwnPropertyDescriptor(globalThis, 'localStorage');
afterAll(() => {
  modules.forEach((name, index) => mock.module(name, () => originals[index]));
  if (originalStorage) Object.defineProperty(globalThis, 'localStorage', originalStorage);
  else Reflect.deleteProperty(globalThis, 'localStorage');
});

let source: string | null;
let savesSound: boolean;
let config: { identifySpeakersAfterRecording: boolean; companyAfterRecording: string | null; transcriptModelConfig: { provider: string; model: string }; selectedLanguage: string };
const setIdentifySpeakersAfterRecording = mock((_enabled: boolean) => {});
mock.module(modules[0], () => ({ ...originals[0], invoke: async () => ({ auto_save: savesSound }) }));
mock.module(modules[1], () => ({ ...originals[1], useSearchParams: () => new URLSearchParams(source ? { source } : {}) }));
mock.module(modules[2], () => ({ ...originals[2], useConfig: () => ({ ...config, setIdentifySpeakersAfterRecording }) }));
const { SpeakerOffer } = await import('../../src/components/MeetingDetails/SpeakerOffer');
const { SpeakerQueueContext } = await import('../../src/contexts/SpeakerQueueContext');
const { SpeakerQueue } = await import('../../src/lib/speakerQueue');

let view: ReactTestRenderer;
let queue: InstanceType<typeof SpeakerQueue>;
const show = (props: Partial<React.ComponentProps<typeof SpeakerOffer>> = {}) => act(async () => {
  view = create(
    <SpeakerQueueContext.Provider value={queue}>
      <SpeakerOffer meetingId="m" title="Planning" folderPath="/m" isUseful {...props} />
    </SpeakerQueueContext.Provider>,
  );
});
const click = (name: string) => act(async () => {
  view.root.findAllByType('button').find(({ props }) => props.children === name || props['aria-label'] === name)!.props.onClick();
});

beforeEach(() => {
  [source, savesSound] = ['recording', true];
  config = { identifySpeakersAfterRecording: false, companyAfterRecording: null, transcriptModelConfig: { provider: 'parakeet', model: 'small' }, selectedLanguage: 'auto' };
  setIdentifySpeakersAfterRecording.mockClear();
  // Paused, so that a job only waits
  queue = new SpeakerQueue({ start: async () => {}, cancel: async () => {}, isBusy: async () => false }, () => {}, 1);
  const storage = new Map<string, string>();
  Object.defineProperty(globalThis, 'localStorage', {
    configurable: true, value: { getItem: (key: string) => storage.get(key) ?? null, setItem: (key: string, value: string) => storage.set(key, value) },
  });
});
afterEach(async () => { await act(async () => { view.unmount(); }); });

test('after a recording the speakers are offered for this meeting', async () => {
  await show();
  expect(JSON.stringify(view.toJSON())).toContain('downloads 36 MB');
  expect(queue.status('m')).toBeNull();
  await click('In this meeting');
  expect(queue.status('m')).toEqual({ running: false, percent: 0 });
  expect(setIdentifySpeakersAfterRecording).not.toHaveBeenCalled();
  expect(view.toJSON()).toBeNull();
  // It was skipped, or has failed
  await act(async () => { queue.skip('m'); });
  expect(view.toJSON()).toBeNull();
});

test('or for all recordings from now on', async () => {
  await show();
  await click('After every recording');
  expect(setIdentifySpeakersAfterRecording.mock.calls).toEqual([[true]]);
  expect(queue.status('m')).not.toBeNull();
});

test('a closed offer never comes back', async () => {
  await show();
  await click('Do not offer this again');
  expect(view.toJSON()).toBeNull();
  await act(async () => { view.unmount(); });
  await show({ meetingId: 'next' });
  expect(view.toJSON()).toBeNull();
  expect(queue.status('m')).toBeNull();
});

test.each([
  ['a meeting that is opened later', () => { source = null; }],
  ['a recording without its sound', () => { savesSound = false; }],
  ['speakers that come by themselves', () => { config.identifySpeakersAfterRecording = true; }],
  // The speakers would come with a new text by the model on this computer
  ['a text that a company writes', () => { config.companyAfterRecording = 'deepgram/nova-3'; }],
  ['a model that is not on this computer', () => { config.transcriptModelConfig.provider = 'groq'; }],
])('nothing is offered for %s', async (_name, change) => {
  change();
  await show();
  expect(view.toJSON()).toBeNull();
});

test('nothing is offered where there is nobody to tell apart, or no recording', async () => {
  await show({ isUseful: false });
  expect(view.toJSON()).toBeNull();
  await act(async () => { view.unmount(); });
  await show({ folderPath: null });
  expect(view.toJSON()).toBeNull();
});
