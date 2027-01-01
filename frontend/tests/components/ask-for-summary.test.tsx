import React, { useCallback } from 'react';
import { afterAll, afterEach, beforeEach, describe, expect, jest, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import type { MeetingStage } from '../../src/contexts/MeetingStageContext';
import type { SummaryWork } from '../../src/lib/meetingStage';
import type { SpeakerJobStatus } from '../../src/lib/speakerQueue';

// From a click on Summary to the end: the page, the writing of a summary, its panel, and who decides about the light are real
const Nothing = () => null;
const { RecordingStatus } = { ...await import('../../src/contexts/RecordingStateContext') };
const { IDLE, STARTING, RECORDING } = RecordingStatus;
let status: string;
let job: SpeakerJobStatus | null;
let config: { isModelConfigLoading: boolean; isModelConfigSaved: boolean };
let areTemplatesLoading: boolean;
/** What was said, and what the user has noted */
let lines: string[];
let notes: string;
/** What the last request came to, for the page that asks for it */
let tellResult: (result: object) => void;
let toolbar: any;
let parts: any;
let tasksPanel: any;
const invoke = mock(async (command: string, _args?: unknown): Promise<unknown> => {
  if (command === 'api_get_meeting_transcripts') return { transcripts: lines.map((text) => ({ text, timestamp: '00:00' })), total_count: lines.length };
  if (command === 'get_meeting_notes') return notes;
  if (command === 'get_ollama_models') return [{}];
  if (command === 'api_process_transcript') return { process_id: 'run' };
  if (command === 'api_cancel_summary') return { cancelled: true };
  return null;
});
const openSettings = mock((_section: string) => {});
const say = mock((_title: string, _more?: { description?: string; action?: { onClick: () => void } }) => 1);
const details = '../../src/components/MeetingDetails';
const hooks = '../../src/hooks/meeting-details';
const sidebar = { currentMeeting: null, meetings: [], setMeetings() {}, setCurrentMeeting() {}, stopSummaryPolling() {}, startSummaryPolling: (_id: string, _process: string, tell: typeof tellResult) => { tellResult = tell; } };
const fakes: Record<string, () => Record<string, unknown>> = {
  '@tauri-apps/api/core': () => ({ invoke }),
  'next/navigation': () => ({ usePathname: () => '/meeting-details' }),
  sonner: () => ({ toast: { info: say, error: say, success: say, warning: say, dismiss() {} } }),
  [`${details}/MeetingActions`]: () => ({ MeetingActions: Nothing }),
  [`${details}/MeetingHeader`]: () => ({ MeetingHeader: ({ children }: any) => children }),
  [`${details}/DiscussInClaude`]: () => ({ DiscussInClaude: Nothing }),
  [`${details}/TranscriptPanel`]: () => ({ TranscriptPanel: Nothing }),
  [`${details}/SummaryToolbar`]: () => ({ SummaryToolbar: (props: any) => { toolbar = props; return null; } }),
  [`${details}/SummaryTasks`]: () => ({ SummaryTasks: Nothing }),
  [`${details}/NotesPanel`]: () => ({ NotesPanel: ({ onChange }: any) => { React.useEffect(() => onChange(notes), [onChange]); return null; } }),
  [`${details}/TasksPanel`]: () => ({ TasksPanel: (props: any) => { tasksPanel = props; return null; }, TasksToolbar: Nothing }),
  [`${details}/MeetingDetailsSplitView`]: () => ({ MeetingDetailsSplitView: (props: any) => { parts = props; return <>{props.summaryToolbar}<section>{props.summary}</section>{props.notes}{props.tasks}</>; } }),
  '../../src/components/AISummary/BlockNoteSummaryView': () => ({ BlockNoteSummaryView: React.forwardRef(({ summaryData }: any, _ref) => <p>{summaryData.markdown}</p>) }),
  '../../src/components/Sidebar/SidebarProvider': () => ({ useSidebar: () => sidebar }),
  [`${hooks}/useTemplates`]: () => ({ useTemplates: () => ({ isLoading: areTemplatesLoading, selectedTemplate: 'standard_meeting', availableTemplates: [] }) }),
  [`${hooks}/useCopyOperations`]: () => ({ useCopyOperations: () => ({}) }),
  [`${hooks}/useMeetingOperations`]: () => ({ useMeetingOperations: () => ({}) }),
  [`${hooks}/useMeetingSound`]: () => ({ useMeetingSound: () => null }),
  '../../src/hooks/useMeetingSpeakers': () => ({ useMeetingSpeakers: () => ({ speakers: [] }) }),
  '../../src/hooks/useUnfinished': () => ({ useUnfinished() {} }),
  '../../src/lib/summary-language-preferences': () => ({ readMeetingSummaryLanguage: async () => ({ language: 'en' }) }),
  '../../src/contexts/ConfigContext': () => ({ useConfig: () => ({ modelConfig: { provider: 'ollama', model: 'gemma3' }, ...config }) }),
  '../../src/contexts/RecordingStateContext': () => ({ useRecordingState: () => ({ status, isRecording: status === RECORDING, isPaused: false }) }),
  '../../src/contexts/SettingsContext': () => ({ useSettings: () => ({ openSettings }) }),
  '../../src/contexts/SpeakerQueueContext': () => ({ useSpeakerJob: () => job, useSpeakerQueue: () => null }),
  '../../src/contexts/TasksContext': () => ({ useMeetingTasks: () => ({ found: null }) }),
};
const originals = await Promise.all(Object.keys(fakes).map(async (path) => [path, { ...await import(path) }] as const));
for (const [path, exports] of originals) mock.module(path, () => ({ ...exports, ...fakes[path]() }));
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });
const { default: PageContent } = await import('../../src/app/meeting-details/page-content');
const { MeetingStageProvider, useMeetingStage } = await import('../../src/contexts/MeetingStageContext');

let stage: MeetingStage;
let view: ReactTestRenderer;
let isAutomatic: boolean;
/** What page.tsx has read. Null: it could not */
let saved: object | null;
const readSummary = mock(async () => {});
const meeting = (texts: string[]) => ({ id: 'm', title: 'Weekly', transcripts: texts.map((text) => ({ text })) });
let shown: ReturnType<typeof meeting>;
/** What page.tsx does with it */
function Page() {
  stage = useMeetingStage();
  const { report } = stage;
  const tellWork = useCallback(({ isStarting, ...work }: SummaryWork) => report({ meetingId: 'm', isFromRecording: false, isPreparing: isStarting, ...work }), [report]);
  return (
    <PageContent
      {...{ transcriptError: null, isLoadingTranscripts: false, hasMore: false, isLoadingMore: false, loadMoreFailed: false, totalCount: 1, loadedCount: 1 }}
      meeting={shown} segments={shown.transcripts as any} summaryData={null} initialSummary={saved as any} onReadSummary={readSummary} shownId={null} shouldAutoGenerate={isAutomatic} onAutoGenerateComplete={() => { isAutomatic = false; }}
      onRefetchTranscripts={async () => {}} onLoadMore={() => {}} onShowLine={() => {}} onSummaryWork={tellWork}
    />
  );
}
const draw = () => <MeetingStageProvider><Page /></MeetingStageProvider>;
const open = async (texts = ['Shall we begin?']) => {
  lines = texts;
  shown = meeting(texts);
  // As Next does it: what changes together is drawn together, also after an answer of Rust
  await act(async () => { view = create(draw(), { unstable_isConcurrent: true } as any); });
};
const become = (change: () => void) => act(async () => { change(); view.update(draw()); });
const pass = (ms: number) => act(async () => { jest.advanceTimersByTime(ms); });
const button = () => view.root.findAll(({ type, props }) => type === 'button' && String(props['aria-label']).startsWith('Summary'))[0];
const click = () => act(async () => { button().props.onClick(); });
const press = (name: string) => act(async () => { view.root.findAll(({ type, children }) => type === 'button' && children.includes(name))[0].props.onClick(); });
const result = (answer: object) => act(async () => { tellResult({ meeting_id: 'm', data: null, error: null, ...answer }); });
const write = () => result({ status: 'completed', data: { markdown: 'The launch stays.' } });
const requests = () => invoke.mock.calls.filter(([command]) => command === 'api_process_transcript').length;
const panel = () => (parts.side === 'summary' ? JSON.stringify(view.root.findByType('section').findAll(({ type }) => typeof type === 'string').flatMap(({ children }) => children.filter((child) => typeof child === 'string'))) : null);
const light = () => [stage.mood, stage.veil?.caption ?? null];
const WAITS = ['summary', 'Writing the summary'];

const names = ['document', 'window', 'localStorage', 'ResizeObserver', 'IS_REACT_ACT_ENVIRONMENT'];
const before = names.map((name) => Object.getOwnPropertyDescriptor(globalThis, name));
beforeEach(() => {
  jest.useFakeTimers();
  [status, job, notes, areTemplatesLoading, isAutomatic] = [IDLE, null, '', false, false];
  [saved, toolbar] = [{ meeting_id: 'm', status: 'idle', data: null }, undefined];
  config = { isModelConfigLoading: false, isModelConfigSaved: true };
  for (const each of [invoke, openSettings, say, readSummary]) each.mockClear();
  const values = [
    { visibilityState: 'visible' }, { matchMedia: () => ({ matches: false }) }, { getItem: () => null }, class { observe() {} disconnect() {} }, true,
  ];
  names.forEach((name, index) => Object.defineProperty(globalThis, name, { configurable: true, writable: true, value: values[index] }));
});
afterEach(async () => {
  await act(async () => { view.unmount(); });
  jest.useRealTimers();
  names.forEach((name, index) => { if (before[index]) Object.defineProperty(globalThis, name, before[index]!); else Reflect.deleteProperty(globalThis, name); });
});

test('a click on Summary writes it below the light, and the meeting comes out of it with the summary open', async () => {
  await open();
  expect(button().props.title).toBe('Write the summary. The transcript and your notes go to gemma3');
  await click();
  expect([light(), parts.side, requests()]).toEqual([WAITS, null, 1]);
  await pass(60_000);
  expect(light()).toEqual(WAITS);
  await write();
  await pass(400);
  expect([stage.isRising, parts.side]).toEqual([true, null]);
  await pass(1350);
  expect([light(), panel()]).toEqual([['fade', null], expect.stringContaining('The launch stays.')]);
  expect(say).not.toHaveBeenCalled();
  // From now on it opens and closes
  await click();
  expect([parts.side, button().props.title]).toEqual([null, 'Summary']);
  await click();
  expect([parts.side, requests()]).toEqual(['summary', 1]);
});

test('whoever goes to another program meanwhile finds the summary open', async () => {
  await open();
  await click();
  (globalThis.document as any).visibilityState = 'hidden';
  await write();
  await pass(400);
  expect([light(), panel()]).toEqual([['off', null], expect.stringContaining('The launch stays.')]);
  expect(say).not.toHaveBeenCalled();
});

test('a summary that could not be read is read again by a click, and nothing is sent', async () => {
  saved = null;
  await open();
  expect([button().props.title, toolbar]).toEqual(['Summary, could not be read', undefined]);
  await click();
  expect([panel(), light()]).toEqual([expect.stringContaining('The saved summary could not be read.'), ['off', null]]);
  await press('Try again');
  expect([readSummary.mock.calls.length, requests()]).toEqual([1, 0]);
  // There was none: the next click writes it
  await become(() => { saved = { meeting_id: 'm', status: 'idle', data: null }; });
  expect([parts.side, button().props.title]).toEqual([null, 'Write the summary. The transcript and your notes go to gemma3']);
});

test('the focus comes back to the button if it was there, and only then', async () => {
  const focus = mock(() => {});
  const element = { focus };
  lines = ['Shall we begin?'];
  shown = meeting(lines);
  await act(async () => { view = create(draw(), { unstable_isConcurrent: true, createNodeMock: ({ props }: any) => (String(props['aria-label']).startsWith('Summary') ? element : { clientWidth: 0, focus() {} }) } as any); });
  (globalThis.document as any).activeElement = element;
  await click();
  expect(focus).not.toHaveBeenCalled();
  await result({ status: 'error', error: 'No connection' });
  expect([parts.side, focus.mock.calls.length]).toEqual(['summary', 1]);
  // With the mouse, which gives no focus to a button
  (globalThis.document as any).activeElement = {};
  await press('Try again');
  await write();
  await pass(400);
  await pass(1350);
  expect([parts.side, focus.mock.calls.length]).toEqual(['summary', 1]);
});

test('two clicks begin it once, and leave the page alone', async () => {
  await open();
  const { onClick } = button().props;
  await act(async () => { onClick(); onClick(); });
  await click();
  expect([light(), parts.side, requests()]).toEqual([WAITS, null, 1]);
});

test('after "Show the text" the button and the panel say how it goes, and a message when it is ready', async () => {
  await open();
  await click();
  await act(async () => { stage.showText(); });
  expect([light(), parts.side, button().props.title]).toEqual([['strip', null], null, 'Summary, being written']);
  await click();
  expect([panel(), requests()]).toEqual([expect.stringContaining('Writing the summary...'), 1]);
  await click();
  await write();
  expect([parts.side, say.mock.calls.map(([title]) => title)]).toEqual([null, ['The summary is ready']]);
  await act(async () => { say.mock.calls[0][1]!.action!.onClick(); });
  expect(panel()).toContain('The launch stays.');
});

test('if it fails the panel opens with the reason, and trying again begins with the light', async () => {
  await open();
  await click();
  await result({ status: 'failed', error: 'No connection' });
  expect([light(), panel()]).toEqual([['off', null], expect.stringContaining('No connection')]);
  // The page says it itself
  expect(say).not.toHaveBeenCalled();
  await click();
  expect([parts.side, button().props.title]).toEqual([null, 'Summary, could not be written']);
  await click();
  expect([panel(), requests()]).toEqual([expect.stringContaining('No connection'), 1]);
  await press('Try again');
  expect([light(), parts.side, requests()]).toEqual([WAITS, null, 2]);
  await write();
  await pass(400);
  await pass(1350);
  await pass(1350);
  expect(panel()).toContain('The launch stays.');
});

test('if it fails while the text is read, a message says it, and the panel does not open', async () => {
  await open();
  await click();
  await act(async () => { stage.showText(); });
  await result({ status: 'failed', error: 'No connection' });
  expect([parts.side, say.mock.calls.map(([title, more]) => [title, more!.description])]).toEqual([null, [['Could not write the summary', 'No connection']]]);
});

test('without a model the panel leads to the settings, and nothing is sent', async () => {
  config.isModelConfigSaved = false;
  await open();
  // There is a proposal for a model, which nobody has chosen
  expect([button().props.title, tasksPanel.model]).toEqual(['Choose a model in Settings > Summary first', null]);
  await click();
  expect([light(), panel(), requests()]).toEqual([['off', null], expect.stringContaining('No model is chosen'), 0]);
  await press('Choose a model');
  expect(openSettings.mock.calls).toEqual([['summary']]);
  await become(() => { config.isModelConfigSaved = true; });
  expect([parts.side, requests()]).toEqual([null, 0]);
  await click();
  expect([light(), requests()]).toEqual([WAITS, 1]);
});

test('a meeting without text and notes has nothing to summarize, and a message says so', async () => {
  await open([]);
  expect(button().props.title).toBe('There is nothing to summarize');
  await click();
  expect([light(), parts.side, requests()]).toEqual([['off', null], null, 0]);
  expect(say.mock.calls as unknown[]).toEqual([['There is nothing to summarize', { description: 'This meeting has no text and no notes.' }]]);
});

test('a few words are enough, and so are notes', async () => {
  for (const texts of [['Yes.'], []]) {
    notes = texts.length > 0 ? '' : 'Ask Anna';
    await open(texts);
    await click();
    expect([light(), requests()]).toEqual([WAITS, 1]);
    await act(async () => { view.unmount(); });
    invoke.mockClear();
  }
  await open();
});

describe('where the page cannot be veiled the panel says how it goes:', () => {
  test.each(['during a recording', 'while a company gets the sound'])('%s', async (when) => {
    if (when === 'during a recording') status = RECORDING;
    else job = { running: true, percent: 9, company: 'Deepgram' };
    await open();
    await click();
    expect([light(), panel(), requests()]).toEqual([['strip', null], expect.stringContaining('Writing the summary...'), 1]);
    await write();
    expect([panel(), say.mock.calls]).toEqual([expect.stringContaining('The launch stays.'), []]);
  });
});

test('a recording that begins meanwhile takes the veil away, and the summary goes on', async () => {
  await open();
  await click();
  await become(() => { status = STARTING; });
  expect([light(), parts.side, button().props.title]).toEqual([['strip', null], null, 'Summary, being written']);
  await become(() => { status = RECORDING; });
  await write();
  expect([parts.side, say.mock.calls.map(([title]) => title)]).toEqual([null, ['The summary is ready']]);
});

test('a summary that is stopped leaves no empty panel, and can be asked for again', async () => {
  await open();
  await click();
  await act(async () => { stage.showText(); });
  await click();
  expect(toolbar.isGenerating).toBe(true);
  await act(async () => { toolbar.onStop(); });
  expect([parts.side, button().props.title]).toEqual([null, expect.stringContaining('Write the summary.')]);
  await pass(400);
  await click();
  expect([light(), requests()]).toEqual([WAITS, 2]);
});

test('the light comes at once, and the request when the model and the template are known', async () => {
  config.isModelConfigLoading = true;
  areTemplatesLoading = true;
  await open();
  await click();
  await become(() => { config.isModelConfigLoading = false; });
  expect([light(), requests()]).toEqual([WAITS, 0]);
  await become(() => { areTemplatesLoading = false; });
  expect([light(), requests()]).toEqual([WAITS, 1]);
});

test('a summary that begins by itself is not written a second time if the user was faster', async () => {
  areTemplatesLoading = true;
  isAutomatic = true;
  await open();
  await click();
  await become(() => { areTemplatesLoading = false; });
  expect([requests(), isAutomatic]).toEqual([1, false]);
  // Nor was it begun anew
  expect(invoke.mock.calls.filter(([command]) => command === 'get_ollama_models')).toHaveLength(1);
  await act(async () => { stage.showText(); });
  await click();
  await act(async () => { toolbar.onStop(); });
  await become(() => {});
  expect(requests()).toBe(1);
});
