import React from 'react';
import { afterAll, afterEach, beforeEach, describe, expect, jest, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import type { MeetingStage } from '../../src/contexts/MeetingStageContext';
import type { PageWork } from '../../src/lib/meetingStage';
import type { SpeakerJob } from '../../src/lib/speakerQueue';
import type { VoiceAnswer } from '../../src/lib/voices';

const paths = ['@tauri-apps/api/core', 'next/navigation', '../../src/contexts/RecordingStateContext', '../../src/components/Sidebar/SidebarProvider'];
const originals = await Promise.all(paths.map(async (path) => ({ ...await import(path) })));
afterAll(() => { paths.forEach((path, index) => mock.module(path, () => originals[index])); });
const replace = (index: number, parts: object) => mock.module(paths[index], () => ({ ...originals[index], ...parts }));

const { RecordingStatus } = originals[2] as typeof import('../../src/contexts/RecordingStateContext');
const { IDLE, STARTING, RECORDING, STOPPING, PROCESSING_TRANSCRIPTS, SAVING, COMPLETED, ERROR } = RecordingStatus;
const HOME = { id: 'intro-call', title: '' };

/** What the provider sees of the app */
interface App { path: string; status: string; isRecording: boolean; isPaused: boolean; currentMeeting: { id: string; title: string } | null }
let app: App;
let speakers: () => unknown;
let answers: () => Array<Partial<VoiceAnswer>>;
const invoke = mock(async (command: string, _args?: unknown) => {
  if (command === 'get_voice_answers') return answers();
  expect(command).toBe('get_meeting_speakers');
  return speakers();
});
replace(0, { invoke });
replace(1, { usePathname: () => app.path });
replace(2, { useRecordingState: () => app });
replace(3, { useSidebar: () => app });
const { MeetingStageProvider, useMeetingStage } = await import('../../src/contexts/MeetingStageContext');
const { SpeakerQueueContext } = await import('../../src/contexts/SpeakerQueueContext');
const { SpeakerQueue, withCompany } = await import('../../src/lib/speakerQueue');

let stage: MeetingStage;
let page: { visibilityState: string };
let isReduced: boolean;
let queue: InstanceType<typeof SpeakerQueue>;
/** Whose end the queue tells in a message */
let messages: Array<[string, string | null]>;
let view: ReactTestRenderer | undefined;
function Probe() {
  stage = useMeetingStage();
  return null;
}
const draw = () => (
  <SpeakerQueueContext.Provider value={queue}><MeetingStageProvider><Probe /></MeetingStageProvider></SpeakerQueueContext.Provider>
);
const become = (next: Partial<App>) => act(async () => {
  app = { ...app, ...next };
  view!.update(draw());
});
/** The made-up clock goes on */
const pass = (ms: number) => act(async () => { jest.advanceTimersByTime(ms); });
const told = () => [stage.mood, stage.veil?.caption ?? null];
const names = () => stage.veil?.names.map(({ name }) => name);

const globals = ['document', 'window'].map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const);
beforeEach(async () => {
  jest.useFakeTimers();
  page = { visibilityState: 'visible' };
  isReduced = false;
  Object.defineProperty(globalThis, 'document', { configurable: true, value: page });
  Object.defineProperty(globalThis, 'window', { configurable: true, value: { matchMedia: () => ({ matches: isReduced }) } });
  app = { path: '/', status: IDLE, isRecording: false, isPaused: false, currentMeeting: HOME };
  speakers = () => [];
  answers = () => [];
  invoke.mockClear();
  messages = [];
  queue = new SpeakerQueue({ start: async () => {}, cancel: async () => {}, isBusy: async () => false }, ({ meetingId }, error) => { messages.push([meetingId, error]); });
  await act(async () => { view = create(draw()); });
});
afterEach(async () => {
  await act(async () => { view?.unmount(); });
  view = undefined;
  jest.useRealTimers();
  globals.forEach(([name, original]) => {
    if (original) Object.defineProperty(globalThis, name, original); else Reflect.deleteProperty(globalThis, name);
  });
});

const job = (meetingId = 'new'): SpeakerJob => ({ meetingId, title: 'Weekly', folderPath: `/${meetingId}`, provider: 'tinyasr', model: 'en-ru-uk', language: null });
const inQueue = (work: () => void) => act(async () => { work(); });
const progress = (percent: number, its: string) => inQueue(() => queue.handleProgress('new', percent, its));
const finish = (error: string | null = null) => inQueue(() => queue.handleFinished('new', error));

const record = () => become({ status: RECORDING, isRecording: true });
/** As RecordingStateContext tells it: at first the recording is still there */
const stop = async () => {
  await become({ status: STOPPING });
  await become({ isRecording: false });
};
/** As useRecordingStop does it. The meeting is known before the job, and the job before the end */
const save = async (its: SpeakerJob | null = null) => {
  await become({ status: PROCESSING_TRANSCRIPTS });
  await become({ status: SAVING });
  await become({ currentMeeting: { id: 'new', title: 'Weekly' } });
  if (its) await inQueue(() => queue.add(its));
  await become({ status: COMPLETED });
  await inQueue(() => queue.setPaused(false));
};
const report = (work: Partial<PageWork> | null) => act(async () => {
  stage.report(work && { meetingId: 'new', isFromRecording: true, isPreparing: false, isSummarizing: false, ...work });
});
const openMeeting = async (work: Partial<PageWork> = { isPreparing: true }) => {
  await become({ status: IDLE, path: '/meeting-details' });
  await report(work);
};
const leave = async (path: string) => {
  await become({ path });
  await report(null);
};
/** Up to the open page of a meeting whose speakers are looked for */
const recordAndOpen = async (its: SpeakerJob | null = job()) => {
  await record();
  await stop();
  await save(its);
  await pass(2000);
  await openMeeting();
};
const RISE = 1350;
/** The rise begins after a short moment without any work */
const comeOut = async () => {
  await pass(400);
  expect(stage.isRising).toBe(true);
  await pass(RISE);
};

test('the whole way of a recording with speakers and a summary', async () => {
  expect(told()).toEqual(['off', null]);
  expect(stage.isSidebarHidden).toBe(false);
  await record();
  expect(told()).toEqual(['voice', null]);
  expect(stage.isSidebarHidden).toBe(true);
  await become({ isPaused: true });
  expect(stage.mood).toBe('off');
  await become({ isPaused: false });

  await become({ status: STOPPING });
  expect(told()).toEqual(['write', 'Writing the text']);
  expect(stage.veil).toEqual({ caption: 'Writing the text', names: [], meetingId: null, job: null });
  await become({ isRecording: false });
  const seen = [stage.progress];
  await save(job());
  expect(told()).toEqual(['write', 'Writing the text']);
  expect(stage.veil).toMatchObject({ meetingId: 'new', job: { running: true } });
  await pass(2000);
  seen.push(stage.progress);
  await openMeeting();
  await progress(20, 'vad');
  seen.push(stage.progress);
  expect(told()).toEqual(['voices', 'Telling the voices apart']);
  await progress(60, 'transcribing');
  expect(told()).toEqual(['write', 'Writing the text']);
  seen.push(stage.progress);

  speakers = () => [
    { key: 'spk_0', name: 'You', seconds: 9, person_id: null }, { key: 'spk_1', name: 'Anna', seconds: 5, person_id: 'a' },
    { key: 'spk_2', name: null, seconds: 5, person_id: null }, { key: 'spk_3', name: 'Boris', seconds: 1, person_id: 'b' },
  ];
  await progress(80, 'recognizing');
  expect(told()).toEqual(['voices', 'Recognizing people']);
  await progress(90, 'saving');
  expect(told()).toEqual(['voices', 'Recognizing people']);
  const flashes = [stage.flash];
  await finish();
  await report({ isSummarizing: true });
  expect(told()).toEqual(['summary', 'This sounds like Anna']);
  expect(names()).toEqual(['Anna']);
  flashes.push(stage.flash);
  await pass(1600);
  expect(stage.veil).toMatchObject({ caption: 'This sounds like Boris', names: [{ key: 'spk_1', name: 'Anna' }, { key: 'spk_3', name: 'Boris' }] });
  flashes.push(stage.flash);
  await pass(1600);
  expect(stage.veil).toMatchObject({ caption: 'Writing the summary', names: [{ key: 'spk_1', name: 'Anna' }, { key: 'spk_3', name: 'Boris' }] });
  expect(new Set(flashes).size).toBe(3);
  seen.push(stage.progress);
  await pass(20_000);
  seen.push(stage.progress);
  expect(seen).toEqual([...seen].sort((a, b) => a - b));
  expect(new Set(seen).size).toBe(seen.length);
  expect(stage.isSidebarHidden).toBe(true);

  await report({});
  await pass(399);
  expect(stage.isRising).toBe(false);
  await pass(1);
  expect(stage.isRising).toBe(true);
  // The page is hidden until the light is there
  expect(told()).toEqual(['rise', 'Writing the summary']);
  expect(stage.isSidebarHidden).toBe(true);
  await pass(RISE - 1);
  expect(stage.takeSummaryShown('new')).toBe(false);
  expect(stage.isRising).toBe(true);
  await pass(1);
  expect([stage.isRising, stage.veil, stage.mood, stage.isSidebarHidden]).toEqual([false, null, 'fade', false]);
  expect([stage.takeSummaryShown('other'), stage.takeSummaryShown('new'), stage.takeSummaryShown('new')]).toEqual([false, true, false]);
  await pass(5000);
  expect(told()).toEqual(['off', null]);
});

describe('that the speakers are identified', () => {
  test('has no message while the light tells it, and one after "Show the text"', async () => {
    await recordAndOpen();
    await finish();
    expect(messages).toEqual([]);
    await leave('/');

    await recordAndOpen();
    await act(async () => { stage.showText(); });
    await finish();
    expect(messages).toEqual([['new', null]]);
  });

  test('has a message if it is about another meeting, or if it has failed', async () => {
    await recordAndOpen();
    await inQueue(() => queue.add(job('old')));
    await finish('No audio file found');
    await pass(1000);
    await inQueue(() => queue.handleFinished('old', null));
    expect(stage.veil).not.toBeNull();
    expect(messages).toEqual([['new', 'No audio file found'], ['old', null]]);
  });
});

test('what begins while the light rises does not stop it, and goes on below the open page', async () => {
  await recordAndOpen(null);
  await report({});
  await pass(400);
  await report({ isSummarizing: true });
  expect(told()).toEqual(['rise', 'Writing the text']);
  await pass(RISE);
  expect(told()).toEqual(['strip', null]);
  expect(stage.takeSummaryShown('new')).toBe(false);
});

test('without speakers and a summary the page comes out as soon as it is ready, and shows no summary', async () => {
  await recordAndOpen(null);
  expect(told()).toEqual(['write', 'Writing the text']);
  await report({});
  await comeOut();
  expect(stage.veil).toBeNull();
  expect(stage.takeSummaryShown('new')).toBe(false);
  expect(invoke).not.toHaveBeenCalled();
});

describe('a stop that Home does not show', () => {
  test.each(['/meetings', '/people', '/meeting-details'])('leaves the page as it is: %s', async (path) => {
    await become({ path, currentMeeting: { id: 'old', title: 'Planning' } });
    const old = { meetingId: 'old', isFromRecording: false };
    if (path === '/meeting-details') await report(old);
    await record();
    expect([stage.mood, stage.isSidebarHidden]).toEqual(['off', false]);
    await stop();
    await save(job());
    await pass(2000);
    expect(told()).toEqual(['off', null]);
    // The page of the new meeting opens, and only has a strip
    await openMeeting();
    expect(told()).toEqual(['strip', null]);
    await finish();
    await report({ isPreparing: true });
    expect(stage.mood).toBe('strip');
    await report({});
    await pass(400);
    expect([stage.mood, stage.isRising, stage.takeSummaryShown('new')]).toEqual(['off', false, false]);
  });

  test('is not caught up on when the user goes to Home', async () => {
    await become({ path: '/meetings' });
    await record();
    await stop();
    await become({ path: '/' });
    await become({ status: SAVING });
    expect(told()).toEqual(['strip', null]);
    expect(stage.isSidebarHidden).toBe(false);
  });

  test('has no veil if the window is hidden, also when it comes back', async () => {
    await record();
    page.visibilityState = 'hidden';
    await stop();
    page.visibilityState = 'visible';
    await save(job());
    await openMeeting();
    expect(told()).toEqual(['strip', null]);
    expect(stage.isSidebarHidden).toBe(false);
  });
});

test('a recording that goes on while the page is loaded again is one too', async () => {
  // Nobody has told its status then
  await become({ isRecording: true });
  expect([stage.mood, stage.isSidebarHidden]).toEqual(['voice', true]);
  await stop();
  expect(told()).toEqual(['write', 'Writing the text']);
});

test('the next recording is not mistaken for the one before, if Home stays open between them', async () => {
  await record();
  await stop();
  await save(withCompany(job(), 'deepgram/nova-3', 'auto', false));
  await inQueue(() => queue.setPaused(true));
  await become({ status: STARTING });
  await record();
  await stop();
  await become({ status: SAVING });
  // That one still waits for its company, and is the meeting that was opened last
  expect(stage.veil).toEqual({ caption: 'Writing the text', names: [], meetingId: null, job: null });
  await become({ currentMeeting: { id: 'next', title: 'Planning' } });
  await become({ status: COMPLETED });
  expect(stage.veil).toMatchObject({ caption: 'Writing the text', meetingId: 'next', job: null });
  await openMeeting({ meetingId: 'next', isPreparing: true });
  expect(stage.veil).toMatchObject({ meetingId: 'next' });
});

test('the page of the new meeting is known without its name too', async () => {
  await record();
  await stop();
  await become({ status: COMPLETED });
  await openMeeting();
  expect(stage.veil).toMatchObject({ meetingId: 'new' });
});

test('the user knows which company gets the sound, and can refuse, from the first moment on', async () => {
  await record();
  await stop();
  await save(withCompany(job(), 'deepgram/nova-3', 'auto', false));
  const notice = 'The sound of this meeting will be sent to Deepgram';
  // While Home is still there, while the page opens, and later
  expect(stage.veil).toMatchObject({ caption: notice, meetingId: 'new', job: { running: false, company: 'Deepgram' } });
  await pass(2000);
  await become({ status: IDLE });
  expect(stage.veil?.caption).toBe(notice);
  await become({ path: '/meeting-details' });
  expect(stage.veil?.caption).toBe(notice);
  await report({ isPreparing: true });
  await pass(7900);
  expect(stage.veil).toMatchObject({ caption: notice, job: { running: false } });
  // What the button does
  await inQueue(() => queue.refuseCompany(stage.veil!.meetingId!));
  expect(stage.veil).toMatchObject({ job: null, meetingId: 'new' });
  await report({});
  await pass(400);
  expect(stage.isRising).toBe(true);
});

test('after a refusal the speakers are looked for here, and no other meeting is named', async () => {
  await recordAndOpen(withCompany(job(), 'deepgram/nova-3', 'auto', true));
  expect(stage.veil?.caption).toBe('The sound of this meeting will be sent to Deepgram');
  await inQueue(() => queue.refuseCompany('new'));
  // The queue looks again only after a moment
  expect(stage.veil).toMatchObject({ caption: 'Writing the text', job: { running: false } });
  await pass(1000);
  expect(stage.veil).toMatchObject({ caption: 'Writing the text', job: { running: true } });
  await progress(5, 'decoding');
  expect(told()).toEqual(['voices', 'Telling the voices apart']);
});

test('a meeting waits for the one before as long as that is worked on', async () => {
  await inQueue(() => {
    queue.add(withCompany(job('old'), 'deepgram/nova-3', 'auto', false));
    queue.setPaused(false);
  });
  await pass(10_000);
  await inQueue(() => {
    queue.handleProgress('old', 40, 'transcribing');
    // What a company has got goes on during a recording
    queue.setPaused(true);
  });
  await recordAndOpen();
  expect(told()).toEqual(['write', 'Waiting for the meeting before']);
  await inQueue(() => queue.handleFinished('old', null));
  expect(stage.veil).toMatchObject({ caption: 'Writing the text', job: { running: true } });
});

test('a company that is not refused is named until it has written the text', async () => {
  await recordAndOpen(withCompany(job(), 'deepgram/nova-3', 'auto', false));
  await pass(10_000);
  expect(told()).toEqual(['write', 'Preparing the sound for Deepgram...']);
  await progress(40, 'transcribing');
  expect(told()).toEqual(['write', 'Deepgram writes the transcript...']);
  await progress(80, 'saving');
  expect(told()).toEqual(['write', 'Deepgram writes the transcript...']);
});

test('what is done is not taken back if the work begins again without the company', async () => {
  await recordAndOpen(withCompany(job(), 'deepgram/nova-3', 'auto', true));
  await pass(10_000);
  await progress(70, 'transcribing');
  const before = stage.progress;
  await finish('No connection');
  await progress(5, 'decoding');
  expect(told()).toEqual(['voices', 'Telling the voices apart']);
  expect(stage.progress).toBe(before);
});

describe('the veil goes at once, without a rise,', () => {
  const isGone = () => {
    expect([stage.veil, stage.isRising, stage.isSidebarHidden]).toEqual([null, false, false]);
    expect(['off', 'strip']).toContain(stage.mood);
  };

  test('if the meeting cannot be saved', async () => {
    await record();
    await stop();
    await become({ status: SAVING });
    await become({ status: ERROR });
    isGone();
  });

  test('if the recording is discarded, or nothing of it is saved', async () => {
    for (const last of [STOPPING, PROCESSING_TRANSCRIPTS]) {
      await record();
      await become({ status: last });
      expect(stage.veil).not.toBeNull();
      await become({ status: IDLE, isRecording: false });
      isGone();
    }
  });

  test('if the next recording begins, on Home or over the page of the meeting', async () => {
    await record();
    await stop();
    await save();
    await become({ status: STARTING });
    isGone();
    await record();
    expect([stage.mood, stage.isSidebarHidden]).toEqual(['voice', true]);
    await stop();
    await save(job());
    await openMeeting();
    expect(stage.veil).not.toBeNull();
    await become({ status: STARTING });
    isGone();
    // The open meeting still waits for its speakers
    expect(stage.mood).toBe('strip');
  });

  test('if another page or another meeting is opened', async () => {
    await recordAndOpen();
    await leave('/meetings');
    isGone();
    expect(stage.mood).toBe('off');
    await become({ path: '/' });
    expect(stage.mood).toBe('off');

    await recordAndOpen();
    expect(stage.veil).not.toBeNull();
    await leave('/');
    isGone();
    expect(stage.mood).toBe('off');

    await recordAndOpen();
    await report({ meetingId: 'older', isPreparing: true });
    isGone();
    expect(stage.mood).toBe('off');
    await leave('/');

    await recordAndOpen();
    expect(stage.veil).not.toBeNull();
    await report({ meetingId: 'old', isFromRecording: false, isPreparing: true });
    isGone();
    expect(stage.mood).toBe('off');
    // The way back opens it as any other meeting
    await report({ isPreparing: true });
    expect(told()).toEqual(['strip', null]);
  });

  test('if the page of the meeting does not open for 8 seconds', async () => {
    await record();
    await stop();
    await save();
    await pass(60_000);
    expect(stage.veil).not.toBeNull();
    await become({ status: IDLE });
    await pass(7999);
    expect(stage.veil).not.toBeNull();
    await pass(1);
    isGone();
  });

  test('if that page shows an error, also while the speakers are still looked for', async () => {
    await recordAndOpen();
    await progress(20, 'vad');
    await report({ isBroken: true });
    isGone();
    // The work goes on below, and "Try again" does not bring the veil back
    expect(stage.mood).toBe('strip');
    await report({ isPreparing: true });
    expect(told()).toEqual(['strip', null]);
    await finish();
    await report({});
    await pass(400);
    isGone();
    expect(stage.mood).toBe('off');
    await leave('/');

    await recordAndOpen(null);
    await report({ isBroken: true });
    isGone();
    await pass(1000);
    isGone();
    expect(stage.mood).toBe('off');
  });

  test('if that page does not get an answer', async () => {
    await recordAndOpen(null);
    await pass(19_999);
    expect(stage.veil).not.toBeNull();
    await pass(1);
    isGone();
    // What comes after all needs no veil
    await report({ isSummarizing: true });
    expect(told()).toEqual(['strip', null]);
  });
});

test('a long job and a long summary are not taken for a page without an answer', async () => {
  await recordAndOpen();
  await pass(600_000);
  expect(stage.veil).not.toBeNull();
  await finish();
  await report({ isSummarizing: true });
  // Each part begins its time anew
  expect(stage.progress).toBeCloseTo(0.65);
  await pass(600_000);
  expect(told()).toEqual(['summary', 'Writing the summary']);
  expect(stage.progress).toBeLessThanOrEqual(0.95);
});

test('a summary that fails does not keep the page, and is not opened as a new one', async () => {
  await recordAndOpen(null);
  await report({ isSummarizing: true });
  await report({ hasFailed: true });
  await comeOut();
  expect(stage.veil).toBeNull();
  expect(stage.takeSummaryShown('new')).toBe(false);
});

test('speakers that cannot be identified do not keep the page', async () => {
  await recordAndOpen();
  await finish('No audio file found');
  await report({});
  await comeOut();
  expect(stage.veil).toBeNull();
});

test('the next recording does not have the names of the one before', async () => {
  speakers = () => [{ key: 'spk_1', name: 'Anna', seconds: 5, person_id: 'a' }];
  await recordAndOpen();
  await progress(80, 'recognizing');
  await finish();
  expect(names()).toEqual(['Anna']);
  await leave('/');
  await record();
  await stop();
  expect(stage.veil).toMatchObject({ caption: 'Writing the text', names: [] });
});

test('the user is not told who they are, also if Tandem knows their voice and has written their name', async () => {
  speakers = () => [
    { key: 'spk_0', name: 'Dmitry', seconds: 9, person_id: 'd' }, { key: 'spk_1', name: 'Anna', seconds: 5, person_id: 'a' },
    { key: 'spk_2', name: 'Boris', seconds: 1, person_id: 'b' },
  ];
  answers = () => [
    { speaker_key: 'spk_0', person_id: 'd', state: 'named', is_user: true },
    { speaker_key: 'spk_1', person_id: 'a', state: 'named', is_user: false },
    { speaker_key: 'spk_2', person_id: 'b', state: 'named', is_user: false },
  ];
  await recordAndOpen();
  await progress(80, 'recognizing');
  const before = stage.flash;
  await finish();
  expect(stage.veil).toMatchObject({ caption: 'This sounds like Anna', names: [{ key: 'spk_1', name: 'Anna' }] });
  await pass(1600);
  await pass(1600);
  expect(names()).toEqual(['Anna', 'Boris']);
  expect(stage.flash).toBe(before + 2);
});

test.each(['speakers', 'answers'])('names that cannot be read are left out: %s', async (missing) => {
  speakers = () => [{ key: 'spk_0', name: 'Dmitry', seconds: 9, person_id: 'd' }];
  const fail = () => { throw 'Database is locked'; };
  if (missing === 'speakers') speakers = fail;
  // Without them nobody knows whether this is the user
  else answers = fail;
  await recordAndOpen();
  await progress(80, 'recognizing');
  await finish();
  expect(stage.veil).toMatchObject({ caption: 'Recognizing people', names: [] });
});

test('nobody is told to be recognized if no voices were compared', async () => {
  // This meeting was continued, so it has names from before
  speakers = () => [{ key: 'spk_1', name: 'Anna', seconds: 5, person_id: 'a' }];
  await recordAndOpen();
  await finish('No audio file found');
  await pass(100);
  expect(stage.veil).toMatchObject({ names: [] });
  expect(invoke).not.toHaveBeenCalled();
});

describe('between the speakers and the summary', () => {
  beforeEach(async () => {
    await recordAndOpen();
    await progress(50, 'speakers');
    await finish();
  });

  test('the light goes on, and says nothing new', async () => {
    await pass(5000);
    expect(told()).toEqual(['voices', 'Telling the voices apart']);
    expect(stage.isRising).toBe(false);
  });

  test('a short moment without any work is not the end', async () => {
    await report({});
    await pass(399);
    await report({ isPreparing: true });
    await pass(1000);
    await report({});
    await pass(399);
    await report({ isSummarizing: true });
    await pass(1000);
    expect(told()).toEqual(['summary', 'Writing the summary']);
  });

  test('the page is loaded again if the meeting was continued, and that is not the end either', async () => {
    await act(async () => {
      stage.report(null);
      stage.report({ meetingId: 'new', isFromRecording: true, isPreparing: true, isSummarizing: false });
    });
    await pass(1000);
    expect(stage.veil).not.toBeNull();
  });
});

test('nothing rises in a hidden window: the meeting is just open then', async () => {
  await recordAndOpen(null);
  await report({ isSummarizing: true });
  page.visibilityState = 'hidden';
  await report({});
  await pass(400);
  expect([told(), stage.isRising, stage.takeSummaryShown('new')]).toEqual([['off', null], false, false]);
});

test('with less motion the page is there at once, with its new summary', async () => {
  isReduced = true;
  await recordAndOpen(null);
  await report({ isSummarizing: true });
  await report({});
  await pass(400);
  expect([stage.veil, stage.isRising, stage.mood]).toEqual([null, false, 'fade']);
  expect(stage.takeSummaryShown('new')).toBe(true);
});

test('a summary that nobody took is not opened by a later visit', async () => {
  await recordAndOpen(null);
  await report({ isSummarizing: true });
  await report({});
  await comeOut();
  await leave('/meetings');
  await pass(3000);
  await openMeeting({ isFromRecording: false });
  expect(stage.takeSummaryShown('new')).toBe(false);
});

describe('the text is shown before the end', () => {
  test('the page is there, the light is a strip until the work is done, and nothing rises', async () => {
    await recordAndOpen();
    await act(async () => { stage.showText(); });
    expect([told(), stage.isSidebarHidden]).toEqual([['strip', null], false]);
    await progress(80, 'recognizing');
    await finish();
    // The page itself has the names
    expect(invoke).not.toHaveBeenCalled();
    expect(stage.mood).toBe('strip');
    await report({ isSummarizing: true });
    expect(stage.mood).toBe('strip');
    await report({});
    await pass(400);
    expect([stage.mood, stage.isRising, stage.takeSummaryShown('new')]).toEqual(['off', false, false]);
  });

  test('also on Home, and the veil does not come back with the page of the meeting', async () => {
    await record();
    await stop();
    await act(async () => { stage.showText(); });
    expect([told(), stage.isSidebarHidden]).toEqual([['strip', null], false]);
    await save();
    await openMeeting();
    expect(told()).toEqual(['strip', null]);
  });
});

test('the sidebar is shown until the recording is over', async () => {
  await record();
  await act(async () => { stage.showSidebar(); });
  expect(stage.isSidebarHidden).toBe(false);
  await become({ path: '/meetings' });
  await become({ path: '/' });
  expect(stage.isSidebarHidden).toBe(false);
  await stop();
  expect(stage.isSidebarHidden).toBe(true);
  await become({ status: ERROR });
  await record();
  expect(stage.isSidebarHidden).toBe(true);
});

describe('an open meeting', () => {
  beforeEach(async () => { await become({ path: '/meeting-details', currentMeeting: { id: 'new', title: 'Weekly' } }); });

  test('has a strip while work goes on that the user has started', async () => {
    await report({ isFromRecording: false });
    await report({ isFromRecording: false, isSummarizing: true });
    expect([told(), stage.isSidebarHidden]).toEqual([['strip', null], false]);
    await report({ isFromRecording: false });
    await pass(400);
    expect(stage.mood).toBe('off');
    await inQueue(() => queue.add(job()));
    expect(stage.mood).toBe('strip');
  });

  test('has none any more when its own work is done, also while a recording is saved', async () => {
    await report({ isFromRecording: false, isSummarizing: true });
    await record();
    await stop();
    await report({ isFromRecording: false });
    await pass(400);
    expect(stage.mood).toBe('off');
    // Its page closes a moment after Home is there
    await become({ path: '/' });
    expect(stage.mood).toBe('strip');
  });

  test('has none while it only loads', async () => {
    await report({ isFromRecording: true, isPreparing: true });
    await pass(1000);
    expect(stage.mood).toBe('off');
  });
});

describe('a summary that the user has asked for in an open meeting', () => {
  const ask = (more: Partial<PageWork> = {}) => report({ isFromRecording: false, isAsked: true, isSummarizing: true, ...more });
  const opened = { isFromRecording: false };
  beforeEach(async () => {
    await become({ path: '/meeting-details', currentMeeting: { id: 'new', title: 'Weekly' } });
    await report(opened);
    expect([told(), stage.canVeil]).toEqual([['off', null], true]);
    await ask({ isSummarizing: false, isPreparing: true });
  });

  test('has the light from the first moment on, and the meeting comes out of it with the summary', async () => {
    expect([told(), stage.isSidebarHidden]).toEqual([['summary', 'Writing the summary'], true]);
    const before = stage.progress;
    await ask();
    await pass(30_000);
    expect(told()).toEqual(['summary', 'Writing the summary']);
    expect(stage.progress).toBeGreaterThan(before);
    await report(opened);
    await comeOut();
    expect([stage.veil, stage.mood, stage.isSidebarHidden]).toEqual([null, 'fade', false]);
    expect(stage.takeSummaryShown('new')).toBe(true);
  });

  test('goes on below the text if that is shown', async () => {
    await ask();
    await act(async () => { stage.showText(); });
    expect([told(), stage.isSidebarHidden]).toEqual([['strip', null], false]);
    await report({ ...opened, isSummarizing: true });
    await report(opened);
    await pass(400);
    expect([stage.mood, stage.isRising, stage.takeSummaryShown('new')]).toEqual(['off', false, false]);
  });

  test('leaves no light and opens nothing if it fails', async () => {
    await ask();
    await report({ ...opened, hasFailed: true });
    expect([told(), stage.isSidebarHidden]).toEqual([['off', null], false]);
    await pass(5000);
    expect([stage.isRising, stage.takeSummaryShown('new')]).toEqual([false, false]);
  });

  test('is ready without the rise if motion is reduced, and is open without all of it in a hidden window', async () => {
    isReduced = true;
    await ask();
    await report(opened);
    await pass(400);
    expect([stage.veil, stage.isRising, stage.takeSummaryShown('new')]).toEqual([null, false, true]);
    await pass(3000);
    await ask();
    page.visibilityState = 'hidden';
    await report(opened);
    await pass(400);
    expect([told(), stage.isRising, stage.takeSummaryShown('new')]).toEqual([['off', null], false, true]);
    // It is opened once
    expect(stage.takeSummaryShown('new')).toBe(false);
  });

  test('gives way to a recording and to another page', async () => {
    await ask();
    await become({ status: STARTING });
    expect([told(), stage.canVeil, stage.isSidebarHidden]).toEqual([['strip', null], false, false]);
    await become({ status: IDLE });
    expect(told()).toEqual(['strip', null]);
    await report(opened);
    await pass(400);
    await ask();
    expect(told()).toEqual(['summary', 'Writing the summary']);
    await leave('/meetings');
    expect([told(), stage.isSidebarHidden]).toEqual([['off', null], false]);
  });

  test('does not hide that the speakers are identified: the veil has not told that', async () => {
    await ask();
    await inQueue(() => { queue.add(job()); queue.setPaused(false); });
    await pass(2000);
    await progress(80, 'recognizing');
    expect(told()).toEqual(['summary', 'Writing the summary']);
    await finish();
    expect([told(), names(), messages]).toEqual([['summary', 'Writing the summary'], [], [['new', null]]]);
  });
});

test('outside of the provider nothing happens, and nothing is veiled', async () => {
  await act(async () => { view!.update(<Probe />); });
  await act(async () => { stage.report(null); stage.showText(); stage.showSidebar(); });
  expect(stage).toMatchObject({ mood: 'off', veil: null, isRising: false, isSidebarHidden: false });
  expect(stage.takeSummaryShown('new')).toBe(false);
});
