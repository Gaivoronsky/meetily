import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

// From the start of a recording to the job in the queue: who may get the sound
const contexts = '../../src/contexts';
const names = [
  '@tauri-apps/api/core', '@tauri-apps/api/event', 'next/navigation', 'sonner', '@tauri-apps/plugin-store', '../../src/lib/analytics',
  `${contexts}/TranscriptContext`, `${contexts}/RecordingStateContext`, `${contexts}/ConfigContext`, '../../src/components/Sidebar/SidebarProvider',
  '../../src/services/storageService', '../../src/services/transcriptService', '../../src/lib/summary-language-preferences',
];
const originals = await Promise.all(names.map(async (name) => ({ ...await import(name) })));
const globals = ['window', 'localStorage', 'sessionStorage', 'setTimeout'].map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const);
afterAll(() => { names.forEach((name, index) => mock.module(name, () => originals[index])); });

let lines: Array<{ text: string; duration: number }>;
let savesSound: boolean;
let withSpeakers: boolean;
let joins: boolean;
const listeners = new Map<string, (event: { payload: unknown }) => unknown>();
const invoke = mock(async (command: string): Promise<unknown> => {
  if (command === 'get_recording_preferences') return { auto_save: savesSound };
  if (command === 'join_meetings') {
    if (!joins) throw 'Only one of the recordings has sound';
    return { title: 'Weekly', folder_path: '/weekly' };
  }
  return null;
});
const quiet = { success: () => 1, info() {}, warning() {}, error() {}, dismiss() {} };
const nothing = new Proxy({}, { get: () => async () => null });
const actual = (index: number, changed: object) => mock.module(names[index], () => ({ ...originals[index], ...changed }));
actual(0, { invoke });
actual(1, { listen: async (name: string, listener: (event: { payload: unknown }) => unknown) => { listeners.set(name, listener); return () => {}; } });
actual(2, { useRouter: () => ({ push() {} }) });
actual(3, { toast: quiet });
actual(4, { Store: { load: async () => ({ get: async () => 2 }) } });
actual(5, { default: nothing });
actual(6, { useTranscripts: () => ({ transcriptsRef: { get current() { return lines; } }, flushBuffer() {}, clearTranscripts() {}, meetingTitle: 'Weekly', markMeetingAsSaved: async () => {} }) });
actual(7, { useRecordingState: () => ({ status: 'idle', setStatus() {} }) });
actual(8, { useConfig: () => ({ identifySpeakersAfterRecording: withSpeakers, transcriptModelConfig: { provider: 'parakeet', model: 'v3' }, selectedLanguage: 'auto' }) });
actual(9, { useSidebar: () => ({ refetchMeetings: async () => {}, setCurrentMeeting() {}, setMeetings() {}, meetings: [], setIsMeetingActive() {} }) });
actual(10, { storageService: { saveMeeting: async () => ({ meeting_id: 'new' }), getMeeting: async () => ({ title: 'Weekly' }) } });
actual(11, { transcriptService: { getTranscriptionStatus: async () => ({ is_processing: false, chunks_in_queue: 0, last_activity_ms: 0 }) } });
actual(12, { applyPinnedSummaryLanguageToMeeting: async () => true });
const { RecordingPostProcessingProvider } = await import('../../src/contexts/RecordingPostProcessingProvider');
const { SpeakerQueueContext } = await import('../../src/contexts/SpeakerQueueContext');
const { keepCompanyChoice } = await import('../../src/lib/companyAfterRecording');
const { wantToContinue } = await import('../../src/lib/continueMeeting');

const add = mock((_job: any) => {});
let view: ReactTestRenderer;
const storage = () => {
  const values = new Map<string, string>();
  return {
    getItem: (key: string) => values.get(key) ?? null, setItem: (key: string, value: string) => { values.set(key, value); }, removeItem: (key: string) => { values.delete(key); },
  };
};
const set = (name: string, value: unknown) => Object.defineProperty(globalThis, name, { configurable: true, writable: true, value });

beforeEach(async () => {
  lines = [{ text: 'Shall we begin?', duration: 3 }, { text: 'Yes, let us start with the plan.', duration: 4 }];
  [savesSound, withSpeakers, joins] = [true, false, true];
  add.mockClear();
  set('window', { dispatchEvent() {} });
  set('localStorage', storage());
  set('sessionStorage', storage());
  // The stop waits for seconds
  const wait = globals[3][1]!.value as typeof setTimeout;
  set('setTimeout', (work: () => void) => wait(work, 0));
  await act(async () => {
    view = create(<SpeakerQueueContext.Provider value={{ add } as any}><RecordingPostProcessingProvider>{null}</RecordingPostProcessingProvider></SpeakerQueueContext.Provider>);
  });
});
afterEach(async () => {
  await act(async () => { view.unmount(); });
  for (const [name, original] of globals) {
    if (original) Object.defineProperty(globalThis, name, original);
    else Reflect.deleteProperty(globalThis, name);
  }
});

const start = () => act(async () => { await listeners.get('recording-started')!({ payload: null }); });
/** Who gets the sound of the recording that ends now, and whether the speakers are identified. Null without a job */
const stop = async () => {
  sessionStorage.setItem('last_recording_folder_path', '/new');
  await act(async () => {
    listeners.get('recording-stop-complete')!({ payload: true });
    for (let i = 0; i < 20; i++) await new Promise((resolve) => setTimeout(resolve, 0));
  });
  const job = add.mock.calls.at(-1)?.[0];
  return job ? [job.meetingId, job.company?.model ?? null] : null;
};

test('nothing is sent without a choice', async () => {
  await start();
  expect(await stop()).toBeNull();
  withSpeakers = true;
  await act(async () => { view.update(<SpeakerQueueContext.Provider value={{ add } as any}><RecordingPostProcessingProvider>{null}</RecordingPostProcessingProvider></SpeakerQueueContext.Provider>); });
  await start();
  expect(await stop()).toEqual(['new', null]);
});

test('a company gets the recordings that begin after the choice', async () => {
  await start();
  keepCompanyChoice('deepgram/nova-3');
  // It was chosen in the middle of this one
  expect(await stop()).toBeNull();
  await start();
  expect(await stop()).toEqual(['new', 'deepgram/nova-3']);
});

test('a choice that changes during the recording counts for the next one', async () => {
  keepCompanyChoice('deepgram/nova-3');
  await start();
  keepCompanyChoice('groq/whisper-large-v3');
  expect(await stop()).toBeNull();
  await start();
  keepCompanyChoice(null);
  expect(await stop()).toBeNull();
});

test('nothing is sent of a recording without words, without its sound, or of a few seconds', async () => {
  keepCompanyChoice('deepgram/nova-3');
  for (const [text, duration] of [['Yes.', 2], ['...', 60]] as const) {
    lines = [{ text, duration }];
    await start();
    expect(await stop()).toBeNull();
  }
  lines = [{ text: 'Yes.', duration: 60 }];
  savesSound = false;
  await start();
  expect(await stop()).toBeNull();
});

test('a meeting that is continued is not sent, because its first part can be older than the choice', async () => {
  keepCompanyChoice('deepgram/nova-3');
  wantToContinue({ id: 'old', title: 'Weekly' });
  await start();
  expect(await stop()).toBeNull();

  // The parts stay two meetings, and the new one is as any other
  joins = false;
  wantToContinue({ id: 'old', title: 'Weekly' });
  await start();
  expect(await stop()).toEqual(['new', 'deepgram/nova-3']);
});
