import { afterAll, afterEach, beforeEach, describe, expect, mock, test } from 'bun:test';
import React, { useEffect } from 'react';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import type { SummaryWork } from '../../src/lib/meetingStage';
import type { SummaryProcessResponse } from '../../src/types';

const originalCore = { ...await import('@tauri-apps/api/core') };
const originalPreferences = { ...await import('../../src/lib/summary-language-preferences') };
const originalToast = { ...await import('sonner') };
const originalRecordingState = { ...await import('../../src/contexts/RecordingStateContext') };
const originalNavigation = { ...await import('next/navigation') };
const originalConfig = { ...await import('../../src/contexts/ConfigContext') };
const originalContent = { ...await import('../../src/app/meeting-details/page-content') };
const originalUnfinished = { ...await import('../../src/hooks/useUnfinished') };
afterAll(() => {
  mock.module('@tauri-apps/api/core', () => originalCore);
  mock.module('../../src/lib/summary-language-preferences', () => originalPreferences);
  mock.module('sonner', () => originalToast);
  mock.module('../../src/contexts/RecordingStateContext', () => originalRecordingState);
  mock.module('next/navigation', () => originalNavigation);
  mock.module('../../src/contexts/ConfigContext', () => originalConfig);
  mock.module('../../src/app/meeting-details/page-content', () => originalContent);
  mock.module('../../src/hooks/useUnfinished', () => originalUnfinished);
});

let selectedMeeting = 'meeting-a';
let source: string | null = null;
let shownLine: string | null = null;
/** Who has opened the meeting, if that is in the address */
let from: string | null = null;
let isAutoSummary = false;
let rewritesContinued = false;
mock.module('next/navigation', () => ({
  usePathname: () => '/meeting-details', useRouter: () => ({}),
  useSearchParams: () => new URLSearchParams({ id: selectedMeeting, ...(source && { source }), ...(shownLine && { line: shownLine }), ...(from && { from }) }),
}));
mock.module('../../src/contexts/RecordingStateContext', () => ({
  ...originalRecordingState, useRecordingState: () => ({ isRecording: false }),
}));
mock.module('../../src/contexts/ConfigContext', () => ({ useConfig: () => ({ isAutoSummary, rewritesContinued }) }));
const notify = mock(() => {});
mock.module('sonner', () => ({ toast: { info: notify, error: notify, success: notify, warning: notify } }));
mock.module('../../src/lib/summary-language-preferences', () => ({
  readCachedDetectedSummaryLanguage: async () => null,
  detectAndCacheSummaryLanguage: async () => ({ language: 'en' }),
  readMeetingSummaryLanguage: async () => ({ language: 'en', storage: 'metadata' }),
}));
const metadata = (id: string) => ({ id, title: id, created_at: '2026-09-01', updated_at: '2026-09-01' });
let readMetadata: (id: string) => Promise<unknown>;
let readTranscripts: (id: string, offset: number) => Promise<unknown>;
const transcriptPage = {
  transcripts: [{ id: 'transcript', text: 'Meeting transcript', timestamp: '00:00' }], total_count: 1, has_more: false,
};
/** Enough for a summary that nobody has asked for */
const LONG = 'word '.repeat(30);
let notes = '';
let savedSummary: SummaryProcessResponse;
let saveSummary: () => Promise<void>;
const invoke = mock(async (command: string, args?: Record<string, unknown>): Promise<unknown> => {
  if (command === 'api_get_meetings') return [];
  if (command === 'doodle_sync') return null;
  if (command === 'api_get_summary') return { ...savedSummary, meeting_id: args!.meetingId };
  if (command === 'api_get_meeting_metadata') return readMetadata(args!.meetingId as string);
  if (command === 'api_get_meeting_transcripts') return readTranscripts(args!.meetingId as string, args!.offset as number);
  if (command === 'api_get_model_config') return { model: 'test' };
  if (command === 'api_process_transcript') return { process_id: 'attempt-b' };
  if (command === 'api_cancel_summary') return { cancelled: true };
  if (command === 'api_save_meeting_summary') return saveSummary();
  if (command === 'get_meeting_notes') return notes;
  throw new Error(`Unexpected command: ${command}`);
});
mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
/** What an update would wait for */
const unfinished = { meeting: false, summary: false };
mock.module('../../src/hooks/useUnfinished', () => ({ useUnfinished: (what: keyof typeof unfinished, isGoingOn: boolean) => { unfinished[what] = isGoingOn; } }));
const { SidebarProvider } = await import('../../src/components/Sidebar/SidebarProvider');
const { useSummaryGeneration } = await import('../../src/hooks/meeting-details/useSummaryGeneration');
const { useMeetingData } = await import('../../src/hooks/meeting-details/useMeetingData');

// Use a lightweight content view around the actual route, transcript loader, state hooks and polling provider.
let summaryState: ReturnType<typeof useSummaryGeneration>;
let data: ReturnType<typeof useMeetingData>;
let refresh: () => Promise<void>;
let isUnread: boolean;
let mounts = 0;
let page: { transcript: string; autoSummary: boolean };
let shownId: string | null;
let showLine: (lineId: string) => void;
let shownTimes: number;
let goesBack: boolean;
let program: unknown;
let readSummary: () => Promise<void>;
/** What the content tells about its summary, and that it has begun one by itself */
let tellWork: (work: SummaryWork) => void;
let autoSummaryBegins: () => void;
const showText = (text: string) => {
  readTranscripts = async () => ({ ...transcriptPage, transcripts: [{ ...transcriptPage.transcripts[0], text }] });
};
let transcriptError: string | null;
function SummaryView(props: any) {
  data = useMeetingData(props);
  summaryState = useSummaryGeneration({
    meeting: props.meeting, initialSummary: props.initialSummary, transcripts: data.transcripts,
    modelConfig: { provider: 'ollama', model: 'test', whisperModel: 'base' }, isModelConfigLoading: false,
    selectedTemplate: 'daily_standup', setAiSummary: data.setAiSummary, updateMeetingTitle: data.updateMeetingTitle,
  });
  refresh = props.onRefetchTranscripts;
  readSummary = props.onReadSummary;
  isUnread = props.initialSummary === null;
  transcriptError = props.transcriptError;
  page = { transcript: props.segments[0]?.text, autoSummary: props.shouldAutoGenerate };
  program = props.meeting.program;
  [shownId, shownTimes, showLine, goesBack] = [props.shownId, props.shownTimes, props.onShowLine, props.goesBack];
  [tellWork, autoSummaryBegins] = [props.onSummaryWork, props.onAutoGenerateComplete];
  useEffect(() => { mounts += 1; }, []);
  return <output>{props.meeting.id}:{summaryState.summaryStatus}:{JSON.stringify(data.aiSummary)}</output>;
}
mock.module('../../src/app/meeting-details/page-content', () => ({ default: SummaryView }));
const { default: MeetingDetails } = await import('../../src/app/meeting-details/page');
const { NO_SUMMARY_WORK } = await import('../../src/lib/meetingStage');
const { SpeakerQueueContext } = await import('../../src/contexts/SpeakerQueueContext');
const { SpeakerQueue } = await import('../../src/lib/speakerQueue');
const { MeetingStageContext } = await import('../../src/contexts/MeetingStageContext');

let renderer: ReactTestRenderer | undefined;
let queue: InstanceType<typeof SpeakerQueue>;
/** What the page has told about itself, for the light */
const report = mock((_work: unknown) => {});
const stage = { report } as unknown as React.ContextType<typeof MeetingStageContext>;
const timers = new Map<number, () => Promise<void>>();
let nextTimer = 0;
const realSetInterval = globalThis.setInterval;
const realClearInterval = globalThis.clearInterval;
const originalDocument = Object.getOwnPropertyDescriptor(globalThis, 'document');
const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
beforeEach(() => {
  Object.defineProperty(globalThis, 'window', { configurable: true, value: new EventTarget() });
  Object.defineProperty(globalThis, 'document', {
    configurable: true,
    value: Object.assign(new EventTarget(), { visibilityState: 'visible' }),
  });
  selectedMeeting = 'meeting-a';
  [source, shownLine, from] = [null, null, null];
  [isAutoSummary, rewritesContinued] = [false, false];
  notes = '';
  queue = new SpeakerQueue({ start: async () => {}, cancel: async () => {}, isBusy: async () => false }, () => {}, 1);
  queue.setPaused(false);
  readMetadata = async id => metadata(id);
  readTranscripts = async () => transcriptPage;
  saveSummary = async () => {};
  savedSummary = { meeting_id: selectedMeeting, status: 'pending', start: 'attempt-a', end: null, data: null, error: null, meetingName: 'Meeting A' };
  mounts = 0; timers.clear(); invoke.mockClear(); notify.mockClear(); report.mockClear();
  globalThis.setInterval = ((callback: () => Promise<void>) => {
    const id = ++nextTimer; timers.set(id, callback); return id;
  }) as typeof setInterval;
  globalThis.clearInterval = ((id: number) => { timers.delete(id); }) as typeof clearInterval;
});
afterEach(async () => {
  if (renderer) await act(async () => renderer!.unmount());
  renderer = undefined;
  globalThis.setInterval = realSetInterval;
  globalThis.clearInterval = realClearInterval;
  if (originalDocument) Object.defineProperty(globalThis, 'document', originalDocument);
  else Reflect.deleteProperty(globalThis, 'document');
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow);
  else Reflect.deleteProperty(globalThis, 'window');
});
async function show() {
  await act(async () => {
    const view = (
      <SpeakerQueueContext.Provider value={queue}>
        <SidebarProvider><MeetingStageContext.Provider value={stage}><MeetingDetails /></MeetingStageContext.Provider></SidebarProvider>
      </SpeakerQueueContext.Provider>
    );
    if (renderer) renderer.update(view); else renderer = create(view);
  });
}
async function tick() {
  await act(async () => { for (const callback of [...timers.values()]) await callback(); });
}
const text = () => JSON.stringify(renderer!.toJSON());
async function complete(text: string, attempt: string) {
  savedSummary = { ...savedSummary, status: 'completed', start: attempt, data: { markdown: text } };
  await tick();
}
function deferMetadata() {
  let resolve!: (value: unknown) => void;
  readMetadata = () => new Promise(done => { resolve = done; });
  return async () => { await act(async () => { resolve(metadata(selectedMeeting)); }); };
}

describe('meeting route transcript refresh', () => {
  test('navigation waits for the new meeting first transcript page before mounting its view', async () => {
    await show();
    await complete('Summary A', 'attempt-a');
    selectedMeeting = 'meeting-b';
    savedSummary = { ...savedSummary, meeting_id: selectedMeeting, status: 'idle', data: null, start: null };
    let resolvePage!: (value: unknown) => void;
    readTranscripts = () => new Promise(resolve => { resolvePage = resolve; });
    await show();
    expect(renderer!.root.findAllByType('output')).toHaveLength(0);
    expect(mounts).toBe(1);
    await act(async () => { resolvePage(transcriptPage); });
    expect(text()).toContain('meeting-b');
    expect(summaryState.summaryStatus).toBe('idle');
    expect(text()).not.toContain('Summary A');
    expect(mounts).toBe(2);
  });

  test('the program of the call comes with the meeting, also when it was continued', async () => {
    await show();
    expect(program).toBeUndefined();
    const zoom = { id: 'us.zoom.xos', name: 'Zoom' };
    readMetadata = async (id) => ({ ...metadata(id), program: zoom });
    await act(async () => { await refresh(); });
    expect(program).toEqual(zoom);
  });

  test('completed regeneration survives refresh without reviving the original pending attempt', async () => {
    await show();
    await complete('Summary A', 'attempt-a');
    await act(async () => { await summaryState.handleRegenerateSummary(); });
    await complete('Summary B', 'attempt-b');
    expect(text()).toContain('Summary B');
    const finishRefresh = deferMetadata();
    await act(async () => { void refresh(); });
    expect(text()).toContain('Summary B');
    expect(timers.size).toBe(0);
    expect(mounts).toBe(1);
    await finishRefresh();
    await tick();
    expect(summaryState.summaryStatus).toBe('completed');
    expect(text()).toContain('Summary B');
    expect(timers.size).toBe(0);
    expect(mounts).toBe(1);
  });

  test('refresh during regeneration keeps the current attempt and its Stop token', async () => {
    await show();
    await complete('Summary A', 'attempt-a');
    await act(async () => { await summaryState.handleRegenerateSummary(); });
    const currentTimer = [...timers.keys()][0];
    const finishRefresh = deferMetadata();
    await act(async () => { void refresh(); });
    expect([...timers.keys()]).toEqual([currentTimer]);
    expect(summaryState.summaryStatus).toBe('regenerating');
    await finishRefresh();
    expect([...timers.keys()]).toEqual([currentTimer]);
    expect(summaryState.summaryStatus).toBe('regenerating');
    await act(async () => { await summaryState.handleStopGeneration(); });
    expect(invoke.mock.calls.find(([command]) => command === 'api_cancel_summary')?.[1]?.processId).toBe('attempt-b');
    expect(timers.size).toBe(0);
  });
});

test('a failed refresh leaves the page open, and only a meeting that was never loaded is replaced by the error', async () => {
  const fail = async () => { throw new Error('Database is locked'); };
  await show();
  readTranscripts = fail;
  await act(async () => { await refresh(); });
  expect(transcriptError).toBe('Could not load the transcript');
  expect(mounts).toBe(1);
  readTranscripts = async () => transcriptPage;
  await act(async () => { await refresh(); });
  expect(transcriptError).toBe(null);
  expect(page.transcript).toBe('Meeting transcript');
  expect(mounts).toBe(1);

  selectedMeeting = 'meeting-b';
  readTranscripts = fail;
  await show();
  expect(renderer!.root.findAllByType('output')).toHaveLength(0);
  expect(text()).toContain('Could not load the transcript');
});

test('an edit made while the summary is being saved is still unsaved', async () => {
  const summary = (content: string) => ({
    notes: { title: 'Notes', blocks: [{ id: '1', type: 'text', content, color: 'default' }] },
  }) as unknown as Parameters<typeof data.handleSummaryChange>[0];
  await show();
  await act(async () => { data.handleSummaryChange(summary('First')); });
  let finishSaving!: () => void;
  saveSummary = () => new Promise<void>((resolve) => { finishSaving = resolve; });
  await act(async () => { void data.saveAllChanges(); });
  await act(async () => { data.handleSummaryChange(summary('Second')); });
  await act(async () => { finishSaving(); });
  expect([data.isSummaryDirty, unfinished.summary]).toEqual([true, true]);
  saveSummary = async () => {};
  await act(async () => { await data.saveAllChanges(); });
  expect([data.isSummaryDirty, unfinished.summary]).toEqual([false, false]);
});

describe('a new recording that waits for its speakers', () => {
  const finish = (error: string | null) => act(async () => { queue.handleFinished('meeting-a', error); });
  beforeEach(() => {
    source = 'recording';
    isAutoSummary = true;
    savedSummary = { ...savedSummary, status: 'idle', start: null };
    showText(`live ${LONG}`);
    queue.add({
      meetingId: 'meeting-a', title: 'Meeting A', folderPath: '/a', provider: 'tinyasr', model: 'en-ru-uk', language: null,
    });
  });

  test('shows them when they are ready, and only then starts the automatic summary', async () => {
    await show();
    expect(page).toEqual({ transcript: `live ${LONG}`, autoSummary: false });
    showText(`speakers ${LONG}`);
    await finish(null);
    expect(page).toEqual({ transcript: `speakers ${LONG}`, autoSummary: true });
  });

  test('gets the summary of a text that only the whole recording has', async () => {
    showText('');
    await show();
    // The page still has the old text when the new one is there
    let answer!: () => void;
    readTranscripts = () => new Promise((resolve) => {
      answer = () => resolve({ ...transcriptPage, transcripts: [{ ...transcriptPage.transcripts[0], text: `whole ${LONG}` }] });
    });
    await finish(null);
    expect(page.autoSummary).toBe(false);
    await act(async () => { answer(); });
    expect(page).toEqual({ transcript: `whole ${LONG}`, autoSummary: true });
  });

  test('gets its summary when the speakers cannot be identified', async () => {
    await show();
    await finish('No audio file found');
    expect(page).toEqual({ transcript: `live ${LONG}`, autoSummary: true });
  });

  test('gets the summary on the next visit if the page was left, but only once', async () => {
    await show();
    const leave = async () => { await act(async () => renderer!.unmount()); renderer = undefined; };
    await leave();
    await finish(null);
    source = null;
    await show();
    expect(page.autoSummary).toBe(true);
    await leave();
    await show();
    expect(page.autoSummary).toBe(false);
  });

  test('gets no summary if automatic summaries are off', async () => {
    isAutoSummary = false;
    await show();
    await finish(null);
    expect(page.autoSummary).toBe(false);
  });
});

test('without speaker identification the automatic summary starts at once', async () => {
  source = 'recording';
  isAutoSummary = true;
  savedSummary = { ...savedSummary, status: 'idle', start: null };
  showText(LONG);
  await show();
  expect(page.autoSummary).toBe(true);
});

describe('a recording with only a few words', () => {
  beforeEach(() => {
    source = 'recording';
    isAutoSummary = true;
    savedSummary = { ...savedSummary, status: 'idle', start: null };
  });

  test('gets no summary by itself', async () => {
    showText('Can you hear me?');
    await show();
    expect(page.autoSummary).toBe(false);
  });

  test('gets one if there are notes, also without any words', async () => {
    notes = 'Budget: ask Anna';
    readTranscripts = async () => ({ transcripts: [], total_count: 0, has_more: false });
    await show();
    expect(page.autoSummary).toBe(true);
  });
});

describe('a meeting that was continued after its summary', () => {
  const summary = (may_be_edited: boolean): SummaryProcessResponse => ({
    ...savedSummary, status: 'completed', data: { markdown: 'First part' }, first_part_only: { template_id: 'retro', may_be_edited },
  });
  beforeEach(() => {
    source = 'recording';
    isAutoSummary = true;
    savedSummary = summary(false);
  });

  test('gets a new one if nobody has changed the old one', async () => {
    await show();
    expect(page.autoSummary).toBe(true);
    expect(text()).toContain('First part');
  });

  test('gets a new one without automatic summaries too, if that is switched on, but never the first one', async () => {
    [isAutoSummary, rewritesContinued] = [false, true];
    await show();
    expect(page.autoSummary).toBe(true);
    await act(async () => renderer!.unmount());
    renderer = undefined;
    savedSummary = { ...savedSummary, status: 'idle', data: null, first_part_only: null };
    showText(LONG);
    await show();
    expect(page.autoSummary).toBe(false);
  });

  test('keeps what was changed by hand also with that setting', async () => {
    [isAutoSummary, rewritesContinued] = [false, true];
    savedSummary = summary(true);
    await show();
    expect(page.autoSummary).toBe(false);
  });

  test.each(['changed by hand', 'automatic summaries off', 'opened later'])('keeps the old one: %s', async (reason) => {
    if (reason === 'changed by hand') savedSummary = summary(true);
    if (reason === 'automatic summaries off') isAutoSummary = false;
    if (reason === 'opened later') source = null;
    await show();
    expect(page.autoSummary).toBe(false);
  });

  test('keeps the old one if it was changed while the speakers were identified', async () => {
    queue.add({ meetingId: 'meeting-a', title: 'Meeting A', folderPath: '/a', provider: 'tinyasr', model: 'en-ru-uk', language: null });
    await show();
    expect(page.autoSummary).toBe(false);
    savedSummary = summary(true);
    await act(async () => { queue.handleFinished('meeting-a', null); });
    expect(page.autoSummary).toBe(false);
  });
});

test('a meeting that got a new part is loaded again while it is open', async () => {
  await show();
  expect(mounts).toBe(1);
  readTranscripts = async () => ({ ...transcriptPage, transcripts: [{ ...(transcriptPage as any).transcripts[0], text: 'Both parts' }] });
  await act(async () => { window.dispatchEvent(new Event('meeting-continued')); });
  expect(mounts).toBe(2);
  expect(page.transcript).toBe('Both parts');
});

test('the address leads to a line, also to another one while the meeting is open', async () => {
  const offsets: number[] = [];
  readTranscripts = async (_id, offset) => {
    offsets.push(offset);
    return { transcripts: [{ id: `line-${offset}`, text: 'Hello', timestamp: '', audio_start_time: offset }], total_count: 5, has_more: offset < 4 };
  };
  shownLine = 'line-1';
  await show();
  expect([shownId, offsets, mounts]).toEqual(['line-1', [0, 1], 1]);
  shownLine = 'line-3';
  await show();
  expect([shownId, offsets, mounts]).toEqual(['line-3', [0, 1, 2, 3], 1]);
  shownLine = null;
  await show();
  expect([shownId, offsets.length, mounts]).toEqual([null, 4, 1]);
});

test('a task leads to its line, in any page and also twice, and not any more in another meeting', async () => {
  const offsets: number[] = [];
  readTranscripts = async (_id, offset) => {
    offsets.push(offset);
    return { transcripts: [{ id: `line-${offset}`, text: 'Hello', timestamp: '', audio_start_time: offset }], total_count: 5, has_more: offset < 4 };
  };
  shownLine = 'line-1';
  await show();
  await act(async () => showLine('line-3'));
  expect([shownId, shownTimes, offsets, mounts]).toEqual(['line-3', 1, [0, 1, 2, 3], 1]);
  await act(async () => showLine('line-3'));
  expect([shownId, shownTimes, offsets.length]).toEqual(['line-3', 2, 4]);
  // The text was read again, and only its first page
  await act(async () => { await refresh(); });
  expect(offsets).toEqual([0, 1, 2, 3, 0]);
  await act(async () => showLine('line-3'));
  expect(offsets).toEqual([0, 1, 2, 3, 0, 1, 2, 3]);
  shownLine = null;
  selectedMeeting = 'meeting-b';
  await show();
  expect(shownId).toBeNull();
});

test('the way back is the same one while a meeting is loading, and if that failed', async () => {
  const wayBack = () => renderer!.root.findAllByProps({ title: 'Back' }).length > 0;
  for (const read of [() => new Promise(() => {}), async () => { throw new Error('Database unavailable'); }]) {
    readMetadata = read;
    // From a remark or a task, from a sample of the voice, from a task without a line, and from the list of meetings
    for ([shownLine, from] of [['line-1', null], [null, 'person'], [null, 'tasks'], [null, null]]) {
      await show();
      expect(wayBack()).toBe(shownLine !== null || from !== null);
      await act(async () => renderer!.unmount());
      renderer = undefined;
    }
  }
});

test('the open meeting knows whether another page than the list of meetings has opened it', async () => {
  const found: boolean[] = [];
  for ([shownLine, from] of [['line-1', null], [null, 'person'], [null, 'tasks'], [null, null]]) {
    await show();
    found.push(goesBack);
  }
  expect(found).toEqual([true, true, true, false]);
});

test('a summary that cannot be read is not taken for none, and can be read again', async () => {
  [source, isAutoSummary] = ['recording', true];
  showText(LONG);
  savedSummary = { ...savedSummary, status: 'completed', start: null, data: { markdown: 'Summary' } };
  const usual = invoke.getMockImplementation()!;
  invoke.mockImplementation(async (command, args) => {
    if (command === 'api_get_summary') throw new Error('Database is locked');
    return usual(command, args);
  });
  await show();
  expect([isUnread, page.autoSummary]).toEqual([true, false]);
  await act(async () => { await readSummary(); });
  expect(isUnread).toBe(true);
  invoke.mockImplementation(usual);
  await act(async () => { await readSummary(); });
  expect([isUnread, page.autoSummary]).toEqual([false, false]);
  expect(text()).toContain('markdown');
});

describe('the page tells whether it has something left to do', () => {
  const work = (more: object = {}) => ({ meetingId: 'meeting-a', isFromRecording: true, isPreparing: false, isSummarizing: false, isAsked: false, hasFailed: false, isBroken: false, ...more });
  const told = () => report.mock.calls.at(-1)![0];
  beforeEach(() => {
    source = 'recording';
    isAutoSummary = true;
    savedSummary = { ...savedSummary, status: 'idle', start: null };
    showText(LONG);
  });

  test('from the first moment until its summary is written, without a gap', async () => {
    queue.add({ meetingId: 'meeting-a', title: 'Meeting A', folderPath: '/a', provider: 'tinyasr', model: 'en-ru-uk', language: null });
    const finishLoading = deferMetadata();
    await show();
    expect(told()).toEqual(work({ isPreparing: true }));
    await finishLoading();
    expect(page.autoSummary).toBe(false);
    expect(told()).toEqual(work({ isPreparing: true }));
    // The speakers are there, and the page still has the old text
    const finishRefresh = deferMetadata();
    await act(async () => { queue.handleFinished('meeting-a', null); });
    expect(told()).toEqual(work({ isPreparing: true }));
    let answer!: () => void;
    const usual = invoke.getMockImplementation()!;
    invoke.mockImplementation(async (command, args) => {
      if (command === 'api_get_model_config') await new Promise<void>((resolve) => { answer = resolve; });
      return usual(command, args);
    });
    // It is not decided yet whether there will be a summary
    await finishRefresh();
    expect(page.autoSummary).toBe(false);
    expect(told()).toEqual(work({ isPreparing: true }));
    invoke.mockImplementation(usual);
    await act(async () => { answer(); });
    expect(page.autoSummary).toBe(true);
    await act(async () => { autoSummaryBegins(); tellWork({ ...NO_SUMMARY_WORK, isStarting: true }); });
    expect(page.autoSummary).toBe(false);
    expect(report.mock.calls.map(([told]) => told)).toEqual([work({ isPreparing: true })]);
    expect(unfinished.meeting).toBe(true);
    await act(async () => { tellWork({ ...NO_SUMMARY_WORK, isStarting: true, isSummarizing: true }); });
    expect(told()).toEqual(work({ isPreparing: true, isSummarizing: true }));
    await act(async () => { tellWork({ ...NO_SUMMARY_WORK, isSummarizing: true }); });
    expect(told()).toEqual(work({ isSummarizing: true }));
    // Rust knows that a summary is written
    expect(unfinished.meeting).toBe(false);
    await act(async () => { tellWork({ ...NO_SUMMARY_WORK, hasFailed: true }); });
    expect(told()).toEqual(work({ hasFailed: true }));
    await act(async () => renderer!.unmount());
    renderer = undefined;
    expect(told()).toBeNull();
  });

  test('a summary that the user has asked for, also before its model was looked at', async () => {
    source = null;
    await show();
    await act(async () => { tellWork({ ...NO_SUMMARY_WORK, isStarting: true, isAsked: true }); });
    expect(told()).toEqual(work({ isFromRecording: false, isPreparing: true, isAsked: true }));
    expect(unfinished.meeting).toBe(true);
  });

  test.each(['automatic summaries are off', 'there are only a few words', 'it has its summary'])('nothing is left if %s', async (reason) => {
    if (reason === 'automatic summaries are off') isAutoSummary = false;
    if (reason === 'there are only a few words') showText('Can you hear me?');
    if (reason === 'it has its summary') savedSummary = { ...savedSummary, status: 'completed', data: { markdown: 'Summary' } };
    await show();
    expect(told()).toEqual(work());
  });

  test('that it shows an error instead of the meeting, until that is loaded', async () => {
    const fail = async () => { throw new Error('Database is locked'); };
    queue.add({ meetingId: 'meeting-a', title: 'Meeting A', folderPath: '/a', provider: 'tinyasr', model: 'en-ru-uk', language: null });
    readMetadata = fail;
    await show();
    expect(text()).toContain('Try again');
    expect(told()).toEqual(work({ isBroken: true }));
    const finishLoading = deferMetadata();
    await act(async () => { renderer!.root.findByProps({ children: 'Try again' }).props.onClick(); });
    expect(told()).toEqual(work({ isPreparing: true }));
    await finishLoading();
    expect(page.transcript).toBe(LONG);
    expect(told()).toEqual(work({ isPreparing: true }));

    // An open meeting stays, and has the error in its transcript
    readMetadata = fail;
    await act(async () => { await refresh(); });
    expect(transcriptError).toBe('Failed to load meeting details');
    expect(told()).toEqual(work({ isPreparing: true }));
  });

  test('a meeting that is opened later is not a new recording, and another one is told at once', async () => {
    source = null;
    await show();
    expect(told()).toEqual(work({ isFromRecording: false }));
    await act(async () => { tellWork({ ...NO_SUMMARY_WORK, isSummarizing: true, isAsked: true }); });
    selectedMeeting = 'meeting-b';
    readTranscripts = () => new Promise(() => {});
    await show();
    // Nobody has asked for the summary of this one
    expect(report.mock.calls.map(([told]) => told).filter((told: any) => told?.meetingId === 'meeting-b')).toEqual([
      work({ meetingId: 'meeting-b', isFromRecording: false, isPreparing: true }),
    ]);
    expect(report.mock.calls).not.toContainEqual([null]);
  });
});
