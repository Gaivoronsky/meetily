import React, { memo, useEffect } from 'react';
import { afterAll, afterEach, beforeEach, describe, expect, jest, mock, test } from 'bun:test';
import { act, create, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';
import type { Levels } from '../../src/lib/meetingLight';

// The home page while something is recorded and saved. Only what has nothing to do with that is left out
const Nothing = () => null;
const { RecordingStatus } = { ...await import('../../src/contexts/RecordingStateContext') };
const { IDLE, STARTING, RECORDING, STOPPING, PROCESSING_TRANSCRIPTS, SAVING, COMPLETED } = RecordingStatus;
let recording: { status: string; isRecording: boolean; isPaused: boolean; activeDuration: number | null };
let transcripts: unknown[];
let provider: string;
let settings: { template: string } | null;
let templates: Array<{ id: string; name: string }>;
let tellLevels: ((levels: Levels) => void) | null;
/** No levels come any more */
let fallSilent: () => void;
/** Whether Rust says that the microphone is silent, when it is asked, and later */
let isSilent: boolean;
let tellSilence: (isSilent: boolean) => void;
/** What the editor of the notes gets, and how often it was drawn. Without `hasEditor` its file is not there yet */
let editor: any;
let drawn: number;
let hasEditor: boolean;
let bringEditor: () => void;
const Editor = memo((props: any) => {
  editor = props;
  drawn += 1;
  return <textarea aria-label="Your notes" readOnly={props.isReadOnly} value={props.text} onChange={(event) => props.onChange(event.target.value)} />;
});
const loadNotesEditor = mock(() => new Promise((done) => { bringEditor = () => done(Editor); }));
/** How often the recorder was put into the page, and what it knows */
let recorders = 0;
const [copyTranscript, showModal, showSidebar] = [mock(() => {}), mock((_name: string) => {}), mock(() => {})];
const change = mock(async (_choice: unknown) => {});
const minimize = mock(async () => {});
const stopLevels = mock(() => {});

const home = '../../src/app/_components';
const fakes: Record<string, () => Record<string, unknown>> = {
  '@tauri-apps/api/core': () => ({ invoke: async (command: string) => (
    command === 'api_list_templates' ? templates : command === 'is_recording_microphone_silent' ? isSilent : null
  ) }),
  '@tauri-apps/api/event': () => ({ listen: async (name: string, handler: (event: { payload: boolean }) => void) => {
    if (name === 'recording-microphone-silent') tellSilence = (payload) => handler({ payload });
    return () => {};
  } }),
  '@tauri-apps/api/window': () => ({ getCurrentWindow: () => ({ minimize }) }),
  'next/navigation': () => ({ useRouter: () => ({ push() {} }) }),
  '../../src/contexts/RecordingStateContext': () => ({ useRecordingState: () => ({
    ...recording, setStatus() {}, isStopping: recording.status === STOPPING, isProcessing: recording.status === PROCESSING_TRANSCRIPTS,
  }) }),
  '../../src/contexts/TranscriptContext': () => ({ useTranscripts: () => ({ transcripts, copyTranscript, meetingTitle: 'Meeting 31_12_26' }) }),
  '../../src/contexts/ConfigContext': () => ({ useConfig: () => ({ transcriptModelConfig: { provider, model: 'x' }, betaFeatures: {} }) }),
  '../../src/contexts/ImportDialogContext': () => ({ useImportDialog: () => ({}) }),
  '../../src/contexts/RecordingWindowContext': () => ({ useRecordingWindow: () => ({ settings, error: null, change }) }),
  '../../src/components/Sidebar/SidebarProvider': () => ({ useSidebar: () => ({}) }),
  '../../src/components/RecordingControls': () => ({ RecordingControls: () => {
    useEffect(() => { recorders += 1; }, []);
    return <i data-recorder />;
  } }),
  '../../src/components/ui/select': () => ({
    Select: ({ children, onValueChange, ...props }: any) => <select {...props} onChange={onValueChange}>{children}</select>,
    SelectTrigger: Nothing, SelectValue: Nothing, SelectContent: ({ children }: any) => children,
    SelectItem: (props: any) => <option {...props} />,
  }),
  '../../src/components/Notes/loadNotesEditor': () => ({ loadNotesEditor, loadedNotesEditor: () => (hasEditor ? Editor : null) }),
  '../../src/components/PermissionWarning': () => ({ PermissionWarning: Nothing }),
  '../../src/components/TranscriptRecovery': () => ({ TranscriptRecovery: Nothing }),
  '../../src/components/Dictation/Dictations': () => ({ Dictations: Nothing }),
  '../../src/components/Dictation/PermissionCard': () => ({ PermissionCard: Nothing }),
  '../../src/components/Dictation/SlowConnection': () => ({ SlowConnection: Nothing }),
  '../../src/components/Updates/UpdateCard': () => ({ UpdateCard: () => <i data-updates /> }),
  [`${home}/HomeSummary`]: () => ({ HomeSummary: Nothing }),
  [`${home}/RecentMeetings`]: () => ({ RecentMeetings: Nothing }),
  [`${home}/SettingsModal`]: () => ({ SettingsModals: Nothing }),
  '../../src/components/VirtualizedTranscriptView': () => ({ VirtualizedTranscriptView: () => <i data-text /> }),
  [`${home}/UnsavedTranscript`]: () => ({ UnsavedTranscript: Nothing }),
  [`${home}/useMicrophoneName`]: () => ({ useMicrophoneName: () => 'AirPods Pro' }),
  '../../src/hooks/useMeetingCards': () => ({ useMeetingCards: () => ({}) }),
  '../../src/hooks/useModalState': () => ({ useModalState: () => ({ modals: {}, showModal, hideModal() {} }) }),
  '../../src/hooks/usePermissionCheck': () => ({ usePermissionCheck: () => ({ hasMicrophone: true, hasSystemAudio: true, isChecking: false }) }),
  '../../src/hooks/useRecordingStart': () => ({ useRecordingStart: () => ({ isAutoStarting: false }) }),
  '../../src/hooks/useRecordingStop': () => ({ useRecordingStop: () => ({}) }),
  '../../src/hooks/useTranscriptRecovery': () => ({ useTranscriptRecovery: () => ({ recoverableMeetings: [], checkForRecoverableTranscripts: async () => {} }) }),
  '../../src/lib/recordingLevels': () => ({ watchLevels: (listener: (levels: Levels) => void, onSilence: () => void) => {
    [tellLevels, fallSilent] = [listener, onSilence];
    return () => { tellLevels = null; stopLevels(); };
  } }),
};
const originals = await Promise.all(Object.keys(fakes).map(async (path) => [path, { ...await import(path) }] as const));
for (const [path, exports] of originals) mock.module(path, () => ({ ...exports, ...fakes[path]() }));
const globals = ['window', 'document', 'localStorage', 'sessionStorage'].map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const);
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });
const { default: Home } = await import('../../src/app/page');
const { MeetingStageContext } = await import('../../src/contexts/MeetingStageContext');
const { keepRecordingNotes, readRecordingNotes } = await import('../../src/lib/recordingNotes');
const { readRecordingTitle } = await import('../../src/lib/recordingTitle');
const { recordingHasStarted, wantToContinue } = await import('../../src/lib/continueMeeting');

let isSidebarHidden: boolean;
let view: ReactTestRenderer;
/** What covers the page after the stop, see MeetingVeil */
let veil: object | null;
const draw = () => <MeetingStageContext.Provider value={{ isSidebarHidden, showSidebar, veil } as any}><Home /></MeetingStageContext.Provider>;
const become = (next: Partial<typeof recording>) => act(async () => {
  recording = { ...recording, ...next };
  view.update(draw());
});
const record = () => become({ status: RECORDING, isRecording: true, activeDuration: 760 });
const words = () => JSON.stringify(view.toJSON());
const button = (name: string) => view.root.findAll(({ type, props }) => type === 'button' && props['aria-label'] === name)[0];
const press = (name: string) => act(async () => { button(name).props.onClick(); });
const field = (name: string) => view.root.findAll(({ type, props }) => typeof type === 'string' && props['aria-label'] === name)[0];
const type = (name: string, value: string) => act(async () => { field(name).props.onChange({ target: { value } }); });
const has = (mark: string) => view.root.findAllByProps({ [mark]: true }).length > 0;

const storage = () => {
  const values = new Map<string, string>();
  return {
    getItem: (key: string) => values.get(key) ?? null, setItem: (key: string, value: string) => { values.set(key, value); }, removeItem: (key: string) => { values.delete(key); },
  };
};
beforeEach(async () => {
  recording = { status: IDLE, isRecording: false, isPaused: false, activeDuration: null };
  [transcripts, provider, settings, isSidebarHidden, tellLevels, recorders] = [[], 'parakeet', { template: 'retro' }, true, null, 0];
  templates = [{ id: 'standard_meeting', name: 'Standard meeting' }, { id: 'retro', name: 'Retrospective' }];
  veil = null;
  [editor, drawn, hasEditor] = [undefined, 0, true];
  [isSilent, tellSilence] = [false, () => {}];
  const values = { window: new EventTarget(), document: { visibilityState: 'visible' }, localStorage: storage(), sessionStorage: storage() };
  for (const [name, value] of Object.entries(values)) Object.defineProperty(globalThis, name, { configurable: true, writable: true, value });
  for (const fake of [copyTranscript, showModal, showSidebar, change, minimize, stopLevels, loadNotesEditor]) fake.mockClear();
  await act(async () => { view = create(draw()); });
});
afterEach(async () => {
  await act(async () => { view.unmount(); });
  for (const [name, original] of globals) {
    if (original) Object.defineProperty(globalThis, name, original);
    else Reflect.deleteProperty(globalThis, name);
  }
});

test('the recorder stays the same one from the start until the recording is saved', async () => {
  expect([has('data-recorder'), recorders]).toEqual([true, 1]);
  await record();
  await become({ status: STOPPING });
  await become({ isRecording: false, activeDuration: null });
  // It still waits for the answer of the stop
  expect([has('data-recorder'), recorders]).toEqual([true, 1]);
  await become({ status: PROCESSING_TRANSCRIPTS });
  expect(has('data-recorder')).toBe(false);
});

test('updates are on Home, and never beside a recording', async () => {
  expect(has('data-updates')).toBe(true);
  await record();
  expect(has('data-updates')).toBe(false);
  await become({ status: STOPPING });
  expect(has('data-updates')).toBe(false);
});

test('without a veil the page tells from the first moment on that something is saved', async () => {
  transcripts = [{ id: '1', text: 'Hello' }];
  await record();
  expect(words()).not.toContain('Finalizing');
  await become({ status: STOPPING });
  expect(words()).toContain('Finalizing transcription...');
  await become({ status: SAVING, isRecording: false, activeDuration: null });
  expect(words()).toContain('Saving transcript...');
  await become({ status: COMPLETED });
  expect(words()).toContain('Opening the meeting...');
  // The text is still there
  expect(has('data-text')).toBe(true);
  await become({ status: IDLE });
  expect(words()).not.toContain('Opening the meeting...');
});

test('the veil tells that already, and the page does not repeat it', async () => {
  transcripts = [{ id: '1', text: 'Hello' }];
  await record();
  veil = {};
  await become({ status: STOPPING });
  expect(words()).not.toContain('Finalizing');
  // The words that sink are found by this, see SinkingWords
  expect(view.root.findAllByProps({ 'data-live-text': true })).toHaveLength(1);
  // The user has asked for the text
  veil = null;
  await become({ status: SAVING, isRecording: false, activeDuration: null });
  expect(words()).toContain('Saving transcript...');
});

test('the header has the time, and what belongs to a pause', async () => {
  await record();
  expect(words()).toContain('12:40');
  expect(words()).not.toContain('Paused');
  await become({ isPaused: true, activeDuration: 7530 });
  for (const text of ['2:05:30', 'Paused']) expect(words()).toContain(text);
  await become({ status: STOPPING, isPaused: false });
  expect(words()).not.toContain('2:05:30');
});

test('the window can be minimized, and Tandem is allowed to do that', async () => {
  await record();
  await press('Minimize');
  expect(minimize).toHaveBeenCalledTimes(1);
  const config = await Bun.file(new URL('../../src-tauri/tauri.conf.json', import.meta.url)).json();
  expect(config.app.security.capabilities[0].permissions).toContain('core:window:allow-minimize');
});

test('the sidebar is offered only while it is hidden', async () => {
  await record();
  await press('Show the sidebar');
  expect(showSidebar).toHaveBeenCalledTimes(1);
  // Then the buttons of the window are over the sidebar
  const header = () => String(view.root.findByType('header').props.className);
  expect(header()).toContain('macos:pl-[84px]');
  isSidebarHidden = false;
  await become({});
  expect(button('Show the sidebar')).toBeUndefined();
  expect(header()).not.toContain('macos:pl-[84px]');
});

test('the template of the next summary can be chosen during the recording', async () => {
  await record();
  const select = () => view.root.findByType('select').props;
  expect([select().value, select().disabled]).toEqual(['retro', false]);
  expect(view.root.findAllByType('option').map(({ props }) => props.children)).toEqual(['Standard meeting', 'Retrospective']);
  await act(async () => { select().onChange('standard_meeting'); });
  expect(change.mock.calls).toEqual([[{ template: 'standard_meeting' }]]);
});

test('without the list of the templates nothing can be chosen', async () => {
  templates = [];
  await act(async () => { window.dispatchEvent(new Event('summary-templates-changed')); });
  await record();
  expect(view.root.findByType('select').props).toMatchObject({ value: '', disabled: true });
});

test('the title and the notes are kept while they are typed, and stay as they are when they are saved', async () => {
  await record();
  await type('Meeting title', 'New office');
  await type('Your notes', 'Budget is approved');
  expect([readRecordingTitle(), readRecordingNotes()]).toEqual(['New office', 'Budget is approved']);
  // Another page was open
  await act(async () => { view.unmount(); });
  await act(async () => { view = create(draw()); });
  const shown = () => ['Meeting title', 'Your notes'].map((name) => [field(name).props.value, field(name).props.readOnly]);
  expect(shown()).toEqual([['New office', false], ['Budget is approved', false]]);
  await become({ status: PROCESSING_TRANSCRIPTS, isRecording: false });
  expect(shown().map(([, isReadOnly]) => isReadOnly)).toEqual([false, false]);
  for (const status of [SAVING, COMPLETED]) {
    await become({ status });
    expect(shown()).toEqual([['New office', true], ['Budget is approved', true]]);
  }
});

test('the editor of the notes is not drawn again while the time goes on, and knows the second', async () => {
  await record();
  for (let second = 761; second < 765; second++) await become({ activeDuration: second });
  expect([drawn, editor.now()]).toEqual([1, 764]);
  await become({ isPaused: true });
  expect(editor.now()).toBe(764);
  // The first answer of Rust is not there yet
  await become({ isPaused: false, activeDuration: null });
  expect(editor.now()).toBe(0);
  await become({ status: STOPPING });
  expect(editor.now()).toBeNull();
  await become({ status: PROCESSING_TRANSCRIPTS, isRecording: false });
  expect([drawn, editor.now()]).toEqual([1, null]);
});

test('Home opens without the editor, and asks for it when a recording begins', async () => {
  expect(loadNotesEditor).not.toHaveBeenCalled();
  await become({ status: STARTING });
  expect(loadNotesEditor).toHaveBeenCalledTimes(1);
});

describe('until the editor is there', () => {
  /** The plain field, and what the page has of it */
  let plain: { value: string; selectionEnd: number };
  const open = async () => {
    await act(async () => { view.unmount(); });
    hasEditor = false;
    plain = { value: '', selectionEnd: 0 };
    await act(async () => { view = create(draw(), { createNodeMock: ({ type }) => (type === 'textarea' ? plain : null) }); });
  };
  const typeIn = async (value: string) => { await type('Your notes', value); Object.assign(plain, { value, selectionEnd: value.length }); };
  const bring = () => act(async () => { bringEditor(); });

  test('a plain field takes what is typed, and hands it over with the cursor and the time', async () => {
    await open();
    await record();
    await typeIn('- Budget\nAsk Anna');
    expect(readRecordingNotes()).toBe('- Budget\nAsk Anna');
    plain.selectionEnd = 12;
    (document as any).activeElement = plain;
    await bring();
    expect([editor.text, editor.caret]).toEqual(['- Budget [12:40]\nAsk Anna [12:40]', [1, 5]]);
    expect(readRecordingNotes()).toBe(editor.text);
  });

  test('the cursor does not go to the notes if it was elsewhere, and lines from before get no time', async () => {
    await open();
    keepRecordingNotes('From before');
    await record();
    await typeIn('From before, and more');
    await bring();
    expect([editor.text, editor.caret]).toEqual(['From before, and more', null]);
  });

  test('the word of an input method is finished in the plain field', async () => {
    jest.useFakeTimers();
    try {
      await open();
      await record();
      await act(async () => { field('Your notes').props.onCompositionStart(); });
      await typeIn('ka');
      await bring();
      expect(editor).toBeUndefined();
      await typeIn('\u6f22');
      await act(async () => { field('Your notes').props.onCompositionEnd(); });
      await act(async () => { jest.advanceTimersByTime(200); });
      expect(editor.text).toBe('\u6f22 [12:40]');
    } finally {
      jest.useRealTimers();
    }
  });
});

test('a continued meeting shows its title, which cannot be changed', async () => {
  wantToContinue({ id: 'old', title: 'Weekly' });
  recordingHasStarted();
  await record();
  expect(field('Meeting title').props).toMatchObject({ value: 'Weekly', readOnly: true });
  expect(field('Your notes').props.readOnly).toBe(false);
  // It is forgotten when the parts are joined
  sessionStorage.removeItem('continue_meeting');
  await become({ status: SAVING, isRecording: false });
  expect(field('Meeting title').props.value).toBe('Weekly');
});

test('the microphone is named as long as it records', async () => {
  expect(words()).not.toContain('AirPods Pro');
  await record();
  expect(words()).toContain('AirPods Pro');
  await become({ status: STOPPING, isRecording: false });
  expect(words()).not.toContain('AirPods Pro');
});

test('a silent microphone is told in place of its name, as long as that lasts', async () => {
  await record();
  await act(async () => { tellSilence(true); });
  expect(words()).toContain('Microphone silent');
  expect(words()).toContain('text-warn-ink');
  // Which one it is
  expect(view.root.findAllByProps({ title: 'AirPods Pro' })).toHaveLength(1);
  await act(async () => { tellSilence(false); });
  expect(words()).not.toContain('Microphone silent');
  expect(words()).toContain('AirPods Pro');
  await act(async () => { tellSilence(true); });
  await become({ status: STOPPING });
  expect(words()).not.toContain('Microphone silent');
});

test('a page that opens later asks whether the microphone is silent, and a newer word counts more', async () => {
  isSilent = true;
  await record();
  expect(words()).toContain('Microphone silent');
  // Another page was open, and the microphone is heard again before the answer is there
  await act(async () => { view.unmount(); });
  await act(async () => {
    view = create(draw());
    await Promise.resolve();
    tellSilence(false);
  });
  expect(words()).not.toContain('Microphone silent');
});

test('the text can be copied when there is one, and has a language if the model knows several', async () => {
  await record();
  expect(button('Copy transcript').props.disabled).toBe(true);
  expect(button('Language')).toBeUndefined();
  transcripts = [{ id: '1', text: 'Hello' }];
  provider = 'cohere';
  await become({});
  await press('Copy transcript');
  expect(copyTranscript).toHaveBeenCalledTimes(1);
  await press('Language');
  expect(showModal.mock.calls).toEqual([['languageSettings']]);
});

const SILENT = { you: 0, others: 0 };
const bars = (): Array<{ height: number; color: string }> => view.root.findAll(({ type, props }) => type === 'span' && !!props.style?.transform)
  .map(({ props }: ReactTestInstance) => ({ height: Number(/scaleY\((.+)\)/.exec(props.style.transform)![1]), color: props.style.background }));
const hear = (levels: Levels) => act(async () => { tellLevels!(levels); });

test('the wave shows who is louder, the newest on the right', async () => {
  await record();
  const still = bars();
  expect(still).toHaveLength(11);
  await hear({ you: 0.9, others: 0.2 });
  await hear({ you: 0.1, others: 0.5 });
  const [loud, quieter] = bars().slice(-2);
  expect([loud.color, quieter.color]).toEqual(['var(--speaker-0)', 'var(--speaker-1)']);
  expect(loud.height).toBeGreaterThan(quieter.height);
  expect(quieter.height).toBeGreaterThan(still[0].height);
  expect(bars().slice(0, 9)).toEqual(still.slice(0, 9));
  for (let i = 0; i < 11; i++) await hear(SILENT);
  expect(bars()).toEqual(still);
});

test('nothing moves in silence or in a pause', async () => {
  await record();
  const still = bars();
  const drawn = view.toJSON();
  await hear(SILENT);
  expect(view.toJSON()).toEqual(drawn);
  await hear({ you: 1, others: 0 });
  expect(bars()).not.toEqual(still);
  // The last levels come without an end
  await become({ isPaused: true });
  expect(bars()).toEqual(still);
  expect(tellLevels).toBeNull();
  await become({ isPaused: false });
  expect(tellLevels).not.toBeNull();
  await become({ status: STOPPING });
  expect(tellLevels).toBeNull();
});

test('the wave does not stand still at its last height while a recording is discarded', async () => {
  await record();
  const still = bars();
  await hear({ you: 1, others: 0 });
  await hear({ you: 0.5, others: 0 });
  expect(bars()).not.toEqual(still);
  await act(async () => { fallSilent(); });
  expect(bars()).toEqual(still);
  // It was not discarded after all
  await hear({ you: 1, others: 0 });
  expect(bars()).not.toEqual(still);
});
