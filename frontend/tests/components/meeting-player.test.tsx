import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

// The page, the player and the hook are real, and what is around them is not
const Nothing = () => null;
let transcript: any;
/** Whether the page says that there is a summary, to the hook of the speakers */
let hasSummary: unknown;
/** What the page tells the header about its address */
let goesBack: boolean;
/** What the page gives the view with its parts */
let parts: any;
let generation: object = {};
/** What the page tells the hook of the summary */
let summaryOptions: { isVeiled?: boolean };
const tellEnd = mock((_isShown: boolean) => {});
let isDirty = false;
/** What is known of the tasks, and what the page gives their panel */
let meetingTasks: { tasks: Array<{ state: string }>; search: { state: string } } | null = null;
let tasksPanel: any;
let notesPanel: any;
/** All lines of the transcript, as they are saved */
let saved: Array<{ id: string; audio_start_time?: number }> = [];
const showLine = mock((_id: string) => {});
/** Of the page. 0 is a narrow one too */
let width = 0;
/** What Rust knows of the recording. A list is given one by one */
let seconds: number | null;
/** Rust has not answered yet whether there is one */
let looksFor: Promise<void> | null = null;
let peaks: () => Promise<number[]>;
const asked: Array<[string, any]> = [];
const handlers = new Map<string, Set<(event: { payload: unknown }) => void>>();
let recording = { isRecording: false, status: 'idle' };
const details = '../../src/components/MeetingDetails';
const hooks = '../../src/hooks/meeting-details';
const fakes: Record<string, () => Record<string, unknown>> = {
  '@tauri-apps/api/core': () => ({
    convertFileSrc: (path: string, protocol: string) => `${protocol}://localhost/${encodeURIComponent(path)}`,
    invoke: async (command: string, args: unknown) => {
      asked.push([command, args]);
      if (command === 'find_meeting_sound') { await looksFor; return seconds; }
      if (command === 'get_meeting_peaks') return peaks();
      if (command === 'api_get_meeting_transcripts') return { transcripts: saved, total_count: saved.length };
      if (command === 'get_dictation_peaks') return [1];
      if (command === 'get_dictation_audio') return new ArrayBuffer(44);
      return null;
    },
  }),
  '@tauri-apps/api/event': () => ({
    listen: async (name: string, handler: (event: { payload: unknown }) => void) => {
      handlers.set(name, (handlers.get(name) ?? new Set()).add(handler));
      return () => { handlers.get(name)!.delete(handler); };
    },
  }),
  [`${details}/MeetingActions`]: () => ({ MeetingActions: Nothing }),
  [`${details}/MeetingHeader`]: () => ({ MeetingHeader: (props: any) => { goesBack = props.goesBack; return props.children; } }),
  [`${details}/DiscussInClaude`]: () => ({ DiscussInClaude: Nothing }),
  [`${details}/TranscriptPanel`]: () => ({ TranscriptPanel: (props: any) => { transcript = props; return null; } }),
  [`${details}/SummaryToolbar`]: () => ({ SummaryToolbar: Nothing }),
  [`${details}/SummaryPanel`]: () => ({ SummaryPanel: Nothing }),
  [`${details}/NotesPanel`]: () => ({ NotesPanel: (props: any) => { notesPanel = props; return null; } }),
  [`${details}/TasksPanel`]: () => ({ TasksPanel: (props: any) => { tasksPanel = props; return null; }, TasksToolbar: Nothing }),
  '../../src/contexts/TasksContext': () => ({ useMeetingTasks: () => ({ found: meetingTasks }) }),
  [`${details}/MeetingDetailsSplitView`]: () => ({ WIDE_PAGE: 760, MeetingDetailsSplitView: (props: any) => { parts = props; return <>{props.transcript}{props.player}{props.notes}{props.tasks}</>; } }),
  [`${hooks}/useMeetingData`]: () => ({ useMeetingData: ({ meeting, summaryData }: any) => ({ aiSummary: summaryData, isSummaryDirty: isDirty, transcripts: meeting.transcripts }) }),
  [`${hooks}/useSummaryGeneration`]: () => ({ useSummaryGeneration: (options: typeof summaryOptions) => { summaryOptions = options; return { summaryStatus: 'idle', tellEnd, ...generation }; } }),
  [`${hooks}/useTemplates`]: () => ({ useTemplates: () => ({ isLoading: false }) }),
  [`${hooks}/useCopyOperations`]: () => ({ useCopyOperations: () => ({}) }),
  [`${hooks}/useMeetingOperations`]: () => ({ useMeetingOperations: () => ({}) }),
  '../../src/hooks/useMeetingSpeakers': () => ({ useMeetingSpeakers: (...args: unknown[]) => { hasSummary = args[3]; return { speakers: [] }; } }),
  '../../src/contexts/ConfigContext': () => ({ useConfig: () => ({ modelConfig: { provider: 'ollama', model: 'test' }, isModelConfigLoading: false, isModelConfigSaved: true }) }),
  '../../src/contexts/RecordingStateContext': () => ({ useRecordingState: () => recording }),
};
const originals = await Promise.all(Object.keys(fakes).map(async (path) => [path, { ...await import(path) }] as const));
for (const [path, exports] of originals) mock.module(path, () => ({ ...exports, ...fakes[path]() }));
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });
const { default: PageContent } = await import('../../src/app/meeting-details/page-content');
const { MeetingStageContext } = await import('../../src/contexts/MeetingStageContext');
const { Player } = await import('../../src/components/Dictation/Player');
const { recordingHasStarted, takeContinued, wantToContinue } = await import('../../src/lib/continueMeeting');

const storage = () => {
  const values = new Map<string, string>();
  return { getItem: (key: string) => values.get(key) ?? null, setItem: (key: string, value: string) => { values.set(key, value); }, removeItem: (key: string) => { values.delete(key); } };
};
let frames: Map<number, () => void>;
let nextFrame = 0;
const globals: Record<string, () => unknown> = {
  localStorage: storage, sessionStorage: storage,
  ResizeObserver: () => class { observe() {} disconnect() {} },
  requestAnimationFrame: () => (next: () => void) => { frames.set(++nextFrame, next); return nextFrame; },
  cancelAnimationFrame: () => (id: number) => { frames.delete(id); },
};
const originalGlobals = Object.keys(globals).map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const);
const { createObjectURL, revokeObjectURL } = URL;

/** An audio element, as far as the hook knows it. The metadata wait for `loads`. */
let loads: Promise<unknown>;
let isRefused: boolean;
class Sound {
  currentTime = 0;
  playbackRate = 1;
  defaultPlaybackRate = 1;
  isPlaying = false;
  error = null;
  onloadedmetadata = () => {};
  onerror = () => {};
  address: string | null = null;
  constructor(public props: any) {}
  set src(address: string) {
    this.address = address;
    this.currentTime = 0;
    this.playbackRate = this.defaultPlaybackRate;
    void loads.then(() => (isRefused ? this.onerror() : this.onloadedmetadata()));
  }
  get paused() { return !this.isPlaying; }
  play = async () => { this.isPlaying = true; this.props.onPlay(); };
  // The event comes later, as in a browser
  pause = () => {
    if (!this.isPlaying) return;
    this.isPlaying = false;
    queueMicrotask(() => { if (view) this.props.onPause(); });
  };
  removeAttribute = (name: string) => { if (name === 'src') this.address = null; };
  load = () => {};
}
let sounds: Sound[];
const focused: string[] = [];
let view: ReactTestRenderer | null = null;

const line = (id: string, timestamp: number, endTime: number) => ({ id, text: 'word', timestamp, endTime });
const lines = [line('a', 0, 4), line('b', 10, 14), line('c', 20, 24)];
const page = (props: object = {}) => (
  <PageContent
    {...{ transcriptError: null, isLoadingTranscripts: false, hasMore: false, isLoadingMore: false, loadMoreFailed: false, totalCount: 3, loadedCount: 3 }}
    meeting={{ id: 'meeting-1', transcripts: [] }} segments={lines} summaryData={null} initialSummary={{ status: 'idle', data: null } as any} shownId={null}
    onRefetchTranscripts={async () => {}} onLoadMore={() => {}} onShowLine={showLine} {...props}
  />
);
const show = (element = page()) => act(async () => {
  if (view) view.update(element);
  else view = create(element, { createNodeMock: ({ type, props }: any) => { if (type === 'button') return { focus: () => { focused.push(props['aria-label']); } }; if (type === 'div' && width) return { clientWidth: width }; if (type !== 'audio') return null; sounds.push(new Sound(props)); return sounds.at(-1); } });
});
const leave = async () => {
  const last = view!;
  view = null;
  await act(async () => { last.unmount(); });
};
const button = (title: string) => view!.root.findAll(({ type, props }) => type === 'button' && props.title === title)[0];
const press = (title: string) => act(async () => { button(title).props.onClick(); });
const playFrom = (second: number) => act(async () => { transcript.onPlayFrom(second); });
const tell = (name: string, payload: unknown = null) => act(async () => { handlers.get(name)?.forEach((handler) => handler({ payload })); });
/** The sound goes on until this second */
const goOn = (sound: Sound, second: number) => act(async () => {
  sound.currentTime = second;
  const due = [...frames.values()];
  frames.clear();
  due.forEach((frame) => frame());
});

beforeEach(() => {
  [seconds, peaks, sounds, loads, isRefused, frames] = [600, async () => [0.5, 1], [], Promise.resolve(), false, new Map()];
  recording = { isRecording: false, status: 'idle' };
  asked.length = 0;
  handlers.clear();
  for (const [name, value] of Object.entries(globals)) Object.defineProperty(globalThis, name, { configurable: true, value: value() });
  URL.createObjectURL = () => 'blob:dictation';
  URL.revokeObjectURL = () => {};
});
afterEach(async () => {
  if (view) await leave();
  for (const [name, original] of originalGlobals) {
    if (original) Object.defineProperty(globalThis, name, original);
    else Reflect.deleteProperty(globalThis, name);
  }
  Object.assign(URL, { createObjectURL, revokeObjectURL });
});

test('the header knows whether the page of a person has opened the meeting, for the way back', async () => {
  await show();
  expect(goesBack).toBe(false);
  await show(page({ goesBack: true }));
  expect(goesBack).toBe(true);
});

test('a meeting opens with its transcript alone, also with a summary, and the buttons open and close the rest', async () => {
  await show(page({ summaryData: { markdown: 'Done' } }));
  expect(hasSummary).toBe(true);
  expect(parts.side).toBeNull();
  const pressed = () => ['Summary', 'Notes', 'Tasks'].map((name) => view!.root.findByProps({ type: undefined, 'aria-label': name, variant: 'glass' }).props['aria-pressed']);
  expect(pressed()).toEqual([false, false, false]);
  await press('Summary');
  expect([parts.side, pressed()]).toEqual(['summary', [true, false, false]]);
  await press('Notes');
  expect([parts.side, pressed()]).toEqual(['notes', [false, true, false]]);
  await press('Tasks');
  expect([parts.side, pressed(), tasksPanel.isOpen]).toEqual(['tasks', [false, false, true], true]);
  await press('Close: Tasks');
  expect(parts.side).toBeNull();
  await press('Summary');
  focused.length = 0;
  await act(async () => { parts.onClose(); });
  expect([parts.side, pressed()]).toEqual([null, [false, false, false]]);
  // Where it was before
  expect(focused).toEqual(['Summary']);
});

test('a meeting that comes out of the light with a new summary has it open, and later it has not', async () => {
  let isNew = true;
  const takeSummaryShown = mock((meetingId: string) => {
    const taken = isNew && meetingId === 'meeting-1';
    if (taken) isNew = false;
    return taken;
  });
  const showIn = (veil: object | null) => show((
    <MeetingStageContext.Provider value={{ veil, takeSummaryShown } as any}>{page({ summaryData: { markdown: 'Done' } })}</MeetingStageContext.Provider>
  ) as any);
  tellEnd.mockClear();
  await showIn({});
  // Until then nobody knows how the veil ends
  expect([parts.side, takeSummaryShown.mock.calls, tellEnd.mock.calls]).toEqual([null, [], []]);
  // Its message has to wait for that
  expect(summaryOptions.isVeiled).toBe(true);
  await showIn(null);
  expect([parts.side, tellEnd.mock.calls]).toEqual(['summary', [[true]]]);
  expect(summaryOptions.isVeiled).toBe(false);
  await press('Close: Summary');
  await leave();
  await showIn(null);
  expect([parts.side, tellEnd.mock.calls]).toEqual([null, [[true], [false]]]);
});

test('the text that is shown before the end has no summary beside it, and the page tells what came meanwhile', async () => {
  tellEnd.mockClear();
  const showIn = (veil: object | null) => show((
    <MeetingStageContext.Provider value={{ veil, takeSummaryShown: () => false } as any}>{page()}</MeetingStageContext.Provider>
  ) as any);
  await showIn({});
  await showIn(null);
  expect([parts.side, tellEnd.mock.calls]).toEqual([null, [[false]]]);
});

test('the button says what the closed summary would say', async () => {
  const name = async (state: object, dirty = false) => {
    generation = state;
    isDirty = dirty;
    await show(page({ summaryData: { markdown: 'Done' } }));
    return view!.root.findAll(({ type, props }) => type === 'button' && String(props['aria-label']).startsWith('Summary'))[0].props['aria-label'];
  };
  expect(await name({})).toBe('Summary');
  expect(await name({ summaryStatus: 'summarizing' })).toBe('Summary, being written');
  expect(await name({ summaryStatus: 'error', summaryError: 'No model' })).toBe('Summary, could not be written');
  expect(await name({ isFirstPartOnly: true })).toBe('Summary, about the first part only');
  expect(await name({ isFirstPartOnly: true }, true)).toBe('Summary, unsaved changes');
  expect(button('Notes').props['aria-label']).toBe('Notes');
  await press('Summary, unsaved changes');
  expect(button('Close: Summary').props['aria-label']).toBe('Summary');
  generation = {};
  isDirty = false;
});

test('a summary whose text was deleted by hand stays open, and is not written again by a click, until that is saved', async () => {
  const emptied = () => page({ summaryData: { MeetingName: 'Weekly', _section_order: [] } });
  isDirty = true;
  await show(emptied());
  await press('Summary, unsaved changes');
  expect([parts.side, hasSummary]).toEqual(['summary', true]);
  isDirty = false;
  await show(emptied());
  expect([parts.side, hasSummary]).toEqual([null, false]);
});

test('the button of the tasks says how many are open, and how the search for them goes', async () => {
  const look = async (state: string, tasks: string[] = []) => {
    meetingTasks = { tasks: tasks.map((each) => ({ state: each })), search: { state } };
    await show();
    const { props, children } = view!.root.findAll(({ type, props }) => type === 'button' && String(props['aria-label']).startsWith('Tasks'))[0];
    return [props['aria-label'], JSON.stringify(children.map((child) => (typeof child === 'string' ? child : child.props.className))).includes('bg-warn-ink')];
  };
  expect(await look('never')).toEqual(['Tasks', false]);
  expect(await look('running', ['open'])).toEqual(['Tasks, 1 open, being looked for', false]);
  expect(await look('done', ['open', 'done', 'open'])).toEqual(['Tasks, 2 open', false]);
  expect(await look('failed')).toEqual(['Tasks, could not be looked for', true]);
  // The panel says it itself
  await press('Tasks, could not be looked for');
  expect(await look('failed')).toEqual(['Tasks', false]);
  meetingTasks = null;
});

test('a task leads to its line, and the panel goes only if it stands in the place of the transcript', async () => {
  showLine.mockClear();
  await show();
  await press('Tasks');
  // Without a transcript and notes there is nothing to read
  expect([tasksPanel.model, tasksPanel.canFind]).toEqual(['test', false]);
  await show(page({ meeting: { id: 'meeting-1', transcripts: [{}] } }));
  expect(tasksPanel.canFind).toBe(true);
  await act(async () => { tasksPanel.onShowLine('l1'); });
  expect([parts.side, showLine.mock.calls]).toEqual([null, [['l1']]]);
  await leave();
  width = 900;
  await show();
  await press('Tasks');
  await act(async () => { tasksPanel.onShowLine('l2'); });
  expect([parts.side, showLine.mock.calls]).toEqual(['tasks', [['l1'], ['l2']]]);
  width = 0;
});

test('the time of a note leads to what was said then, also if that is not on the page yet, and is plain text without such times', async () => {
  showLine.mockClear();
  saved = [{ id: 'a', audio_start_time: 0 }, { id: 'b', audio_start_time: 10.4 }, { id: 'far', audio_start_time: 700 }];
  await show();
  await press('Notes');
  await act(async () => { notesPanel.onShowTime(699); });
  // In a narrow window the notes stand in the place of the transcript
  expect([parts.side, showLine.mock.calls]).toEqual([null, [['b']]]);
  await show(page({ segments: lines.map((each) => ({ ...each, hasNoTime: true })) }));
  expect(notesPanel.onShowTime).toBeUndefined();
});

test('a meeting without a recording has no player, and its times are no buttons', async () => {
  seconds = null;
  await show();
  expect(hasSummary).toBe(false);
  expect(sounds).toHaveLength(0);
  expect(transcript.onPlayFrom).toBeUndefined();
  expect(view!.root.findAll(({ props }) => props.style?.['--player'])).toHaveLength(0);
  expect(asked.map(([command]) => command)).not.toContain('get_meeting_peaks');
});

test('sound that is still in parts is put together first, and the open page gets its player then', async () => {
  let joined!: () => void;
  looksFor = new Promise((done) => { joined = done; });
  await show();
  expect(view!.root.findAllByType('audio')).toHaveLength(0);
  expect(transcript.onPlayFrom).toBeUndefined();
  await act(async () => { joined(); });
  looksFor = null;
  expect(view!.root.findAllByType('audio')).toHaveLength(1);
  expect(transcript.onPlayFrom).toBeDefined();
});

test('the window of a speaker says that there is no recording only when that is known', async () => {
  for (const [length, hasSound] of [[null, false], [600, true]] as const) {
    let found!: () => void;
    looksFor = new Promise((done) => { found = done; });
    seconds = length;
    await show();
    expect(transcript.voices.hasSound).toBe(true);
    await act(async () => { found(); });
    expect(transcript.voices.hasSound).toBe(hasSound);
    await leave();
  }
  looksFor = null;
  // It is there again as soon as the new part is joined
  await show();
  wantToContinue({ id: 'meeting-1', title: 'Planning' });
  recordingHasStarted();
  recording = { isRecording: true, status: 'recording' };
  await show();
  expect(view!.root.findAllByType('audio')).toHaveLength(0);
  expect(transcript.voices.hasSound).toBe(true);
  takeContinued();
});

test('it can be played before its wave is there, and is asked for by the ID of the meeting only', async () => {
  let answer = (_peaks: number[]) => {};
  peaks = () => new Promise((done) => { answer = done; });
  await show();
  expect(view!.root.findAll(({ props }) => props.style?.['--player'])).not.toHaveLength(0);
  // Nothing is read before it is wanted
  expect(sounds[0].address).toBeNull();
  await press('Play');
  expect(sounds[0]).toMatchObject({ isPlaying: true, address: 'recording://localhost/meeting-1' });
  await act(async () => { answer([1]); });
  expect(sounds).toHaveLength(1);
  expect(sounds[0].isPlaying).toBe(true);
  expect(asked.filter(([command]) => command.includes('meeting_'))).toEqual([
    ['find_meeting_sound', { meetingId: 'meeting-1' }], ['get_meeting_peaks', { meetingId: 'meeting-1', bars: 56 }],
  ]);
  await press('Pause');
  expect(sounds[0].isPlaying).toBe(false);
  expect(button('Play')).toBeDefined();
});

test('a time in the transcript plays from there, and the line that is heard is marked', async () => {
  await show();
  await playFrom(10);
  expect(sounds[0]).toMatchObject({ isPlaying: true, currentTime: 10 });
  await goOn(sounds[0], 10.5);
  expect(transcript.heardId).toBe('b');
  // Until the next one begins
  await goOn(sounds[0], 18);
  expect(transcript.heardId).toBe('b');
  await goOn(sounds[0], 20);
  expect(transcript.heardId).toBe('c');
  await playFrom(0);
  expect(sounds[0].currentTime).toBe(0);
  await goOn(sounds[0], 0.1);
  expect(transcript.heardId).toBe('a');
  await act(async () => { sounds[0].props.onEnded(); });
  expect(transcript.heardId).toBeNull();
});

test('no line is marked where the transcript is not loaded yet', async () => {
  await show(page({ hasMore: true }));
  await playFrom(20);
  await goOn(sounds[0], 23);
  expect(transcript.heardId).toBe('c');
  await goOn(sounds[0], 300);
  expect(transcript.heardId).toBeNull();
});

test('the speed goes round, and the next meeting has it too', async () => {
  await show();
  const speed = () => button('Speed').props['aria-label'];
  expect(speed()).toBe('Speed 1x');
  await press('Play');
  for (const next of [1.25, 1.5, 2, 1, 1.25]) {
    await press('Speed');
    expect([speed(), sounds[0].playbackRate]).toEqual([`Speed ${next}x`, next]);
  }
  await leave();
  await show();
  expect(speed()).toBe('Speed 1.25x');
  await press('Play');
  expect(sounds[1].playbackRate).toBe(1.25);
});

test('a recording and a dictation stop it, but not the end of a dictation', async () => {
  await show();
  await press('Play');
  await tell('live-dictation', { listening: null, slow: null });
  expect(sounds[0].isPlaying).toBe(true);
  await tell('live-dictation', { listening: { mode_name: 'Message' }, slow: null });
  expect(sounds[0].isPlaying).toBe(false);
  await press('Play');
  await tell('recording-starting');
  expect(sounds[0].isPlaying).toBe(false);
  // Also if it was still being loaded
  await leave();
  let ready = (_: unknown) => {};
  loads = new Promise((done) => { ready = done; });
  await show();
  await press('Play');
  await tell('recording-starting');
  await act(async () => { ready(null); });
  expect(sounds[1].isPlaying).toBe(false);
  expect(button('Play').props.disabled).toBe(false);
});

test('the light over the page stops it, because nobody could do that then', async () => {
  const showIn = (veil: object | null) => show((
    <MeetingStageContext.Provider value={{ veil, takeSummaryShown: () => false } as any}>{page()}</MeetingStageContext.Provider>
  ) as any);
  await showIn(null);
  await press('Play');
  expect(sounds[0].isPlaying).toBe(true);
  await showIn({});
  expect(sounds[0].isPlaying).toBe(false);
  await showIn(null);
  expect(sounds[0].isPlaying).toBe(false);
});

test('a dictation stops it before its microphone is open, and it can be played again if that does not work', async () => {
  await show();
  await press('Play');
  await tell('dictation-starting');
  expect(sounds[0].isPlaying).toBe(false);
  await tell('dictation-cancelled');
  expect([sounds[0].isPlaying, button('Play').props.disabled]).toEqual([false, false]);
  await press('Play');
  expect(sounds[0].isPlaying).toBe(true);
});

test('the button works again at once after a pause from outside, and a second press while it is loaded takes the first one back', async () => {
  await show();
  await press('Play');
  // With the keys for music
  await act(async () => { sounds[0].pause(); });
  await press('Play');
  expect(sounds[0].isPlaying).toBe(true);
  await leave();
  let ready = (_: unknown) => {};
  loads = new Promise((done) => { ready = done; });
  await show();
  await press('Play');
  expect(button('Play').props).toMatchObject({ disabled: false, 'aria-busy': true });
  await press('Play');
  await act(async () => { ready(null); });
  expect(sounds[1].isPlaying).toBe(false);
  await press('Play');
  expect(sounds[1].isPlaying).toBe(true);
});

test('after a pause behind other windows, where nothing is drawn, the place is the right one', async () => {
  await show();
  await playFrom(0);
  // Without a frame
  sounds[0].currentTime = 21;
  await tell('live-dictation', { listening: { mode_name: 'Message' }, slow: null });
  const slider = () => view!.root.findByProps({ role: 'slider' }).props;
  expect([slider()['aria-valuenow'], transcript.heardId]).toEqual([21, 'c']);
  await act(async () => { slider().onKeyDown({ key: 'PageUp', preventDefault() {} }); });
  expect(sounds[0].currentTime).toBe(51);
});

test('only one sound is heard, and the last wish counts', async () => {
  const both = <>{page()}<Player id="one" seconds={9} /></>;
  await show(both);
  // That of the meeting comes later, when its recording is found
  const [dictation, meeting] = sounds;
  const start = (index: number) => act(async () => { view!.root.findAll(({ type, props }) => type === 'button' && ['Play', 'Pause'].includes(props.title))[index].props.onClick(); });
  await start(0);
  await start(1);
  expect([meeting.isPlaying, dictation.isPlaying]).toEqual([false, true]);
  await start(0);
  expect([meeting.isPlaying, dictation.isPlaying]).toEqual([true, false]);
  // With the keys for music
  await act(async () => { await dictation.play(); });
  expect([meeting.isPlaying, dictation.isPlaying]).toEqual([false, true]);
  await leave();
  let ready = (_: unknown) => {};
  loads = new Promise((done) => { ready = done; });
  await show(both);
  await start(1);
  await start(0);
  await act(async () => { ready(null); });
  expect(sounds.slice(2).map(({ isPlaying }) => isPlaying)).toEqual([false, true]);
});

test('it stops when the meeting is left, and nothing of it stays loaded', async () => {
  await show();
  await press('Play');
  await leave();
  expect(sounds[0]).toMatchObject({ isPlaying: false, address: null });
  expect([...handlers.values()].map(({ size }) => size)).toEqual([0, 0, 0]);
});

test('a jump before and while it is loaded counts', async () => {
  const slider = () => view!.root.findByProps({ role: 'slider' });
  const key = (name: string) => act(async () => { slider().props.onKeyDown({ key: name, preventDefault() {} }); });
  await show();
  await key('ArrowRight');
  await press('Play');
  expect(sounds[0]).toMatchObject({ isPlaying: true, currentTime: 5 });
  await leave();
  let ready = (_: unknown) => {};
  loads = new Promise((done) => { ready = done; });
  await show();
  await key('ArrowRight');
  await press('Play');
  await key('ArrowRight');
  await act(async () => { ready(null); });
  expect(sounds[1]).toMatchObject({ isPlaying: true, currentTime: 10 });
  expect(transcript.heardId).toBe('b');
});

test('a recording that cannot be played says so quietly', async () => {
  const error = console.error;
  console.error = () => {};
  isRefused = true;
  await show();
  await press('Play');
  console.error = error;
  expect(JSON.stringify(view!.toJSON())).toContain('This recording cannot be played here');
  expect(view!.root.findAllByType('audio')).toHaveLength(0);
});

test('a meeting that is being continued has no player until its new part is joined', async () => {
  await show();
  await playFrom(10);
  await goOn(sounds[0], 10.5);
  await tell('recording-starting');
  wantToContinue({ id: 'meeting-1', title: 'Planning' });
  recordingHasStarted();
  recording = { isRecording: true, status: 'recording' };
  await show();
  expect(view!.root.findAllByType('audio')).toHaveLength(0);
  takeContinued();
  // With "completed" the parts are joined, but the page still has the old length
  for (const status of ['saving', 'completed']) {
    recording = { isRecording: false, status };
    await show();
    expect(view!.root.findAllByType('audio')).toHaveLength(0);
  }
  recording = { isRecording: false, status: 'idle' };
  await show();
  expect(view!.root.findAllByType('audio')).toHaveLength(1);
  // What was clicked before does not play again by itself
  expect([sounds.at(-1)!.isPlaying, transcript.heardId]).toEqual([false, null]);
  // Another recording has nothing to do with it
  recordingHasStarted();
  recording = { isRecording: true, status: 'recording' };
  await show();
  expect(view!.root.findAllByType('audio')).toHaveLength(1);
});
