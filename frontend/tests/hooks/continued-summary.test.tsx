import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

// Only the page itself is real: when it writes a summary by itself, and what it tells about the old one
const Nothing = () => null;
let panel: any;
let noteText: (notes: string) => void;
let templateOfSummary: string | null | undefined;
const generate = mock(async (_context: string, _keepsTitle?: boolean, _isWanted?: () => boolean) => {});
let summary: { summaryStatus: string; isFirstPartOnly: boolean; summaryError?: string | null };
const tellWork = mock((_work: unknown) => {});
let data: { aiSummary: unknown; isSummaryDirty: boolean };
const details = '../../src/components/MeetingDetails';
const hooks = '../../src/hooks/meeting-details';
const fakes: Record<string, () => Record<string, unknown>> = {
  '@tauri-apps/api/core': () => ({ invoke: async () => null }),
  [`${details}/MeetingActions`]: () => ({ MeetingActions: Nothing }),
  [`${details}/MeetingHeader`]: () => ({ MeetingHeader: Nothing }),
  [`${details}/TranscriptPanel`]: () => ({ TranscriptPanel: Nothing }),
  [`${details}/SummaryToolbar`]: () => ({ SummaryToolbar: Nothing }),
  [`${details}/SummaryPanel`]: () => ({ SummaryPanel: (props: any) => { panel = props; return null; } }),
  [`${details}/NotesPanel`]: () => ({ NotesPanel: ({ onChange }: any) => { noteText = onChange; return null; } }),
  [`${details}/MeetingDetailsSplitView`]: () => ({ MeetingDetailsSplitView: (props: any) => <>{props.summary}{props.notes}</> }),
  [`${hooks}/useMeetingData`]: () => ({ useMeetingData: ({ meeting }: any) => ({ ...data, transcripts: meeting.transcripts }) }),
  [`${hooks}/useSummaryGeneration`]: () => ({ useSummaryGeneration: () => ({ ...summary, handleGenerateSummary: generate, tellEnd() {} }) }),
  [`${hooks}/useTemplates`]: () => ({ useTemplates: (template: any) => { templateOfSummary = template; return { isLoading: false }; } }),
  [`${hooks}/useCopyOperations`]: () => ({ useCopyOperations: () => ({}) }),
  [`${hooks}/useMeetingOperations`]: () => ({ useMeetingOperations: () => ({}) }),
  [`${hooks}/useMeetingSound`]: () => ({ useMeetingSound: () => null }),
  '../../src/hooks/useMeetingSpeakers': () => ({ useMeetingSpeakers: () => ({ speakers: [] }) }),
  '../../src/contexts/ConfigContext': () => ({ useConfig: () => ({ modelConfig: { provider: 'ollama', model: 'test' }, isModelConfigLoading: false }) }),
};
const originals = await Promise.all(Object.keys(fakes).map(async (path) => [path, { ...await import(path) }] as const));
for (const [path, exports] of originals) mock.module(path, () => ({ ...exports, ...fakes[path]() }));
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });
const { default: PageContent } = await import('../../src/app/meeting-details/page-content');

const originalObserver = globalThis.ResizeObserver;
let view: ReactTestRenderer;
const line = (text: string) => ({ id: '1', text, timestamp: '' });
const show = (text: string | null, shouldAutoGenerate: boolean) => act(async () => {
  const lines = text === null ? [] : [line(text)];
  view = create(
    <PageContent
      {...{ transcriptError: null, isLoadingTranscripts: false, hasMore: false, isLoadingMore: false, loadMoreFailed: false, totalCount: 1, loadedCount: 1 }}
      meeting={{ id: 'm', transcripts: lines }} segments={lines as any} summaryData={null} shouldAutoGenerate={shouldAutoGenerate}
      initialSummary={{ first_part_only: summary.isFirstPartOnly ? { template_id: 'retro', may_be_edited: false } : null } as any}
      onRefetchTranscripts={async () => {}} onLoadMore={() => {}} shownId={null} onShowLine={() => {}} onSummaryWork={tellWork}
    />,
  );
});
beforeEach(() => {
  summary = { summaryStatus: 'completed', isFirstPartOnly: true };
  data = { aiSummary: { markdown: 'First part' }, isSummaryDirty: false };
  generate.mockClear();
  tellWork.mockClear();
  (globalThis as any).localStorage = { getItem: () => null, setItem() {}, removeItem() {} };
  (globalThis as any).ResizeObserver = class { observe() {} disconnect() {} };
});
afterEach(async () => {
  await act(async () => view.unmount());
  globalThis.ResizeObserver = originalObserver;
});

test('a continued meeting gets a new summary with the old template, and keeps its title', async () => {
  await show('word '.repeat(30), true);
  expect(templateOfSummary).toBe('retro');
  expect(generate.mock.calls).toEqual([['', true, expect.any(Function)]]);
});

test('a summary does not replace the title that was typed during the recording', async () => {
  summary = { summaryStatus: 'idle', isFirstPartOnly: false };
  const typedFor = (meetingId: string) => {
    (globalThis as any).localStorage.getItem = (key: string) => (key === 'meetings_with_typed_title' ? JSON.stringify([meetingId]) : null);
  };
  typedFor('m');
  await show('word '.repeat(30), true);
  expect(generate.mock.calls).toEqual([['', true, expect.any(Function)]]);
  // Without automatic summaries the first one is written by hand
  await act(async () => { panel.onGenerate(); });
  expect(generate.mock.calls.at(-1)).toEqual(['', true]);
  await act(async () => view.unmount());
  generate.mockClear();
  typedFor('another meeting');
  await show('word '.repeat(30), true);
  expect(generate.mock.calls).toEqual([['', false, expect.any(Function)]]);
});

test('changes that begin while the model is checked are not replaced either', async () => {
  await show('word '.repeat(30), true);
  const isWanted = generate.mock.calls[0][2]!;
  expect(isWanted()).toBe(true);
  data.isSummaryDirty = true;
  // The page is drawn again, as it is when the editor tells that
  await act(async () => { noteText('x'); });
  expect(isWanted()).toBe(false);
});

test('changes that are not saved are never replaced by themselves', async () => {
  data.isSummaryDirty = true;
  await show('word '.repeat(30), true);
  expect(generate).not.toHaveBeenCalled();
  expect(panel).toMatchObject({ isFirstPartOnly: true, isDirty: true });
  await act(async () => { panel.onRewrite(); });
  expect(generate.mock.calls).toEqual([['', true]]);
});

test('a finished summary of the whole meeting is not written again', async () => {
  summary.isFirstPartOnly = false;
  await show('word '.repeat(30), true);
  expect(generate).not.toHaveBeenCalled();
});

test('the page knows what a summary would be written from', async () => {
  summary = { summaryStatus: 'idle', isFirstPartOnly: false };
  data.aiSummary = null;
  await show('Can you hear me?', false);
  expect(panel.basis).toBe('few words');
  await act(async () => { noteText('Ask Anna'); });
  expect(panel.basis).toBe('transcript');
  await act(async () => view.unmount());
  await show(null, false);
  expect(panel.basis).toBe('nothing');
  await act(async () => { noteText('Ask Anna'); });
  expect(panel.basis).toBe('notes');
});

test('the page tells from the start on that a summary is on its way, and how that ends', async () => {
  const told = () => tellWork.mock.calls.at(-1)![0];
  let draws = 0;
  const draw = () => act(async () => { noteText(`${draws++}`); });
  let finishStart!: () => void;
  generate.mockImplementationOnce(() => new Promise<void>((resolve) => { finishStart = resolve; }));
  await show('word '.repeat(30), true);
  // The model is checked, and the status does not know about it yet
  expect(told()).toEqual({ isStarting: true, isSummarizing: false, hasFailed: false });
  summary = { ...summary, summaryStatus: 'processing' };
  await draw();
  expect(told()).toEqual({ isStarting: true, isSummarizing: true, hasFailed: false });
  await act(async () => { finishStart(); });
  expect(told()).toEqual({ isStarting: false, isSummarizing: true, hasFailed: false });
  summary = { ...summary, summaryStatus: 'error', summaryError: 'No connection' };
  await draw();
  expect(told()).toEqual({ isStarting: false, isSummarizing: false, hasFailed: true });
  // The next meeting begins without all that
  await act(async () => view.update(<></>));
  expect(told()).toEqual({ isStarting: false, isSummarizing: false, hasFailed: false });
});

test('a start by hand counts too, also if it fails', async () => {
  summary = { summaryStatus: 'idle', isFirstPartOnly: false };
  await show('word '.repeat(30), false);
  let finishStart!: () => void;
  generate.mockImplementation(() => new Promise<void>((resolve) => { finishStart = resolve; }));
  for (const start of [() => panel.onGenerate(), () => panel.onRewrite()]) {
    await act(async () => { start(); });
    expect(tellWork.mock.calls.at(-1)![0]).toMatchObject({ isStarting: true });
    await act(async () => { finishStart(); });
    expect(tellWork.mock.calls.at(-1)![0]).toMatchObject({ isStarting: false });
  }
  generate.mockImplementation(async () => {});
});
