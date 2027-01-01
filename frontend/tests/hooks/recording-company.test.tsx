import React from 'react';
import { afterAll, afterEach, beforeEach, describe, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

// From the start of a recording to the job in the queue: who may get the sound
const contexts = '../../src/contexts';
const names = [
  '@tauri-apps/api/core', '@tauri-apps/api/event', 'next/navigation', 'sonner',
  `${contexts}/TranscriptContext`, `${contexts}/RecordingStateContext`, `${contexts}/ConfigContext`, '../../src/components/Sidebar/SidebarProvider',
  '../../src/services/storageService', '../../src/services/transcriptService', '../../src/lib/summary-language-preferences',
];
const originals = await Promise.all(names.map(async (name) => ({ ...await import(name) })));
const globals = ['window', 'localStorage', 'sessionStorage', 'setTimeout'].map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const);
afterAll(() => { names.forEach((name, index) => mock.module(name, () => originals[index])); });

let lines: Array<{ text: string; duration: number }>;
let savesSound: boolean;
let withSpeakers: boolean;
let provider: string;
let joins: boolean;
const listeners = new Map<string, (event: { payload: unknown }) => unknown>();
/** What the calendar says about a recording that begins */
let event: { title: string; attendees: string[] } | null;
/** The titles that the new meeting gets, one after the other */
let titles: string[];
let titleFailure: string | null;
const invoke = mock(async (command: string, args?: any): Promise<unknown> => {
  if (command === 'calendar_event_for_recording') return event;
  if (command === 'keep_calendar_event') titles.push(args.event.title);
  if (command === 'api_save_meeting_title') {
    if (titleFailure) throw titleFailure;
    titles.push(args.title);
  }
  if (command === 'get_recording_preferences') return { auto_save: savesSound };
  if (command === 'join_meetings') {
    if (!joins) throw 'Only one of the recordings has sound';
    return { title: 'Weekly', folder_path: '/weekly', begins_at: 90 };
  }
  return null;
});
const warning = mock((_title: string, _options?: { description?: string }) => {});
const success = mock((_title: string, _options?: { description?: string; action?: { label: string } }) => 1);
const dismiss = mock((_id?: number) => {});
const quiet = { success, info() {}, warning, error() {}, dismiss };
const actual = (index: number, changed: object) => mock.module(names[index], () => ({ ...originals[index], ...changed }));
actual(0, { invoke });
/** How many listeners an event has now */
const listening = new Map<string, number>();
actual(1, { listen: async (name: string, listener: (event: { payload: unknown }) => unknown) => {
  // It takes a moment, in which the page can change
  await new Promise((resolve) => queueMicrotask(() => resolve(null)));
  listeners.set(name, listener);
  listening.set(name, (listening.get(name) ?? 0) + 1);
  return () => { listening.set(name, listening.get(name)! - 1); };
} });
const push = mock((_address: string) => {});
actual(2, { useRouter: () => ({ push }) });
actual(3, { toast: quiet });
actual(4, { useTranscripts: () => ({ transcriptsRef: { get current() { return lines; } }, flushBuffer() {}, clearTranscripts() {}, meetingTitle: 'Weekly', markMeetingAsSaved: async () => {} }) });
actual(5, { useRecordingState: () => ({ status: 'idle', setStatus() {} }) });
actual(6, { useConfig: () => ({ identifySpeakersAfterRecording: withSpeakers, transcriptModelConfig: { provider, model: 'v3' }, selectedLanguage: 'auto' }) });
actual(7, { useSidebar: () => ({ refetchMeetings: async () => {}, setCurrentMeeting() {}, setMeetings() {}, meetings: [], setIsMeetingActive() {} }) });
actual(8, { storageService: { saveMeeting: async () => ({ meeting_id: 'new' }), getMeeting: async () => ({ title: 'Weekly' }) } });
actual(9, { transcriptService: { getTranscriptionStatus: async () => ({ is_processing: false, chunks_in_queue: 0, last_activity_ms: 0 }) } });
actual(10, { applyPinnedSummaryLanguageToMeeting: async () => true });
const { RecordingPostProcessingProvider } = await import('../../src/contexts/RecordingPostProcessingProvider');
const { SpeakerQueueContext } = await import('../../src/contexts/SpeakerQueueContext');
const { MeetingStageContext } = await import('../../src/contexts/MeetingStageContext');
const { keepCompanyChoice } = await import('../../src/lib/companyAfterRecording');
const { wantToContinue } = await import('../../src/lib/continueMeeting');
const { hasTypedTitle, keepRecordingTitle, readRecordingTitle } = await import('../../src/lib/recordingTitle');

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
  listening.clear();
  lines = [{ text: 'Shall we begin?', duration: 3 }, { text: 'Yes, let us start with the plan.', duration: 4 }];
  [savesSound, withSpeakers, joins, provider] = [true, false, true, 'parakeet'];
  [event, titles, titleFailure] = [null, [], null];
  for (const fake of [add, warning, success, dismiss, push]) fake.mockClear();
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
/** What is written again on this Mac after the recording that ends now, and from which second on */
const written = async () => {
  add.mockClear();
  await stop();
  const job = add.mock.calls[0]?.[0];
  return job ? [job.meetingId, job.onlyText?.from ?? null] : null;
};
const render = () => act(async () => { view.update(<SpeakerQueueContext.Provider value={{ add } as any}><RecordingPostProcessingProvider>{null}</RecordingPostProcessingProvider></SpeakerQueueContext.Provider>); });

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
  lines = [{ text: 'Yes.', duration: 2 }];
  await start();
  expect(await stop()).toBeNull();
  // The model here looks for words in all of it
  lines = [{ text: '...', duration: 60 }];
  await start();
  expect(await stop()).toEqual(['new', null]);
  add.mockClear();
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

test('a recording without any text is written once more by every model', async () => {
  await start();
  expect(await written()).toBeNull();
  lines = [];
  await start();
  expect(await written()).toEqual(['new', 0]);
  // Whoever wants the speakers gets both at once
  withSpeakers = true;
  await render();
  await start();
  expect(await written()).toEqual(['new', null]);
  savesSound = false;
  await start();
  expect(await written()).toBeNull();
});

test('the quick model writes every recording once more, but not the first part of a meeting that is continued', async () => {
  provider = 'tinyasr';
  await render();
  await start();
  expect(await written()).toEqual(['new', 0]);
  wantToContinue({ id: 'old', title: 'Weekly' });
  await start();
  expect(await written()).toEqual(['old', 90]);
});

test('the end of a recording has one listener, however often the page changes', async () => {
  const change = () => view.update(<SpeakerQueueContext.Provider value={{ add } as any}><RecordingPostProcessingProvider>{null}</RecordingPostProcessingProvider></SpeakerQueueContext.Provider>);
  await act(async () => { for (let i = 0; i < 5; i++) change(); });
  await act(async () => { change(); change(); });
  expect(listening.get('recording-stop-complete')).toBe(1);
});

test('the title that was typed comes after the one of the calendar, and is not taken for the next recording', async () => {
  event = { title: 'Weekly sync', attendees: [] };
  keepRecordingTitle('An earlier one');
  await start();
  expect(readRecordingTitle()).toBe('');
  keepRecordingTitle('New office');
  await stop();
  expect(titles).toEqual(['Weekly sync', 'New office']);
  expect(hasTypedTitle('new')).toBe(true);

  await start();
  keepRecordingTitle('Discarded');
  await act(async () => { listeners.get('recording-cancelled')!({ payload: null }); });
  expect(readRecordingTitle()).toBe('');
});

test('a title that could not be saved is told, and stays', async () => {
  await start();
  keepRecordingTitle('New office');
  titleFailure = 'locked';
  await stop();
  expect(warning.mock.calls).toEqual([['The meeting does not have your title', expect.objectContaining({ description: expect.stringMatching(/“New office”.*locked/) })]]);
  expect(readRecordingTitle()).toBe('New office');
});

test('a recording without text is saved, and nothing is said about why', async () => {
  lines = [];
  await start();
  await stop();
  expect(success.mock.calls.map(([title, options]) => [title, options?.description])).toEqual([['Recording saved', 'It has no text.']]);
});

describe('that the recording is saved', () => {
  /** What covers the page after the stop, see MeetingVeil */
  const veil = (its: object | null) => act(async () => {
    view.update((
      <SpeakerQueueContext.Provider value={{ add } as any}>
        <MeetingStageContext.Provider value={{ veil: its } as any}>
          <RecordingPostProcessingProvider>{null}</RecordingPostProcessingProvider>
        </MeetingStageContext.Provider>
      </SpeakerQueueContext.Provider>
    ));
  });
  const said = () => success.mock.calls.map(([title, options]) => [title, options?.action?.label]);
  const SAVED = [['Recording saved', 'View meeting']];

  test('has a message until the meeting opens', async () => {
    await veil(null);
    await stop();
    expect(said()).toEqual(SAVED);
    expect(push.mock.calls).toEqual([['/meeting-details?id=new&source=recording']]);
    expect(dismiss.mock.calls).toEqual([[1]]);
  });

  test('has none under a veil, and no other message goes with it', async () => {
    await veil({});
    titleFailure = 'locked';
    keepRecordingTitle('New office');
    await stop();
    expect(push).toHaveBeenCalledTimes(1);
    expect(said()).toEqual([]);
    // Without an ID it would take all of them away
    expect(dismiss).not.toHaveBeenCalled();
    expect(warning).toHaveBeenCalledTimes(1);
  });

  test('is told after all if the next recording begins, because the meeting does not open then', async () => {
    await veil({});
    sessionStorage.setItem('autoStartRecording', 'true');
    await stop();
    expect(push).not.toHaveBeenCalled();
    expect(said()).toEqual(SAVED);
  });
});
