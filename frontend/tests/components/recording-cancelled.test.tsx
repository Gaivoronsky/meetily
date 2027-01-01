import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, spyOn, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const modules = ['@tauri-apps/api/core', '@tauri-apps/api/event', 'sonner'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
const { indexedDBService, recordingsIn } = await import('../../src/services/indexedDBService');
const service = { ...indexedDBService };
const originalStorage = globalThis.sessionStorage;
const originalDocument = globalThis.document;
globalThis.document = Object.assign(new EventTarget(), { visibilityState: 'visible' }) as Document;
afterAll(() => {
  modules.forEach((name, index) => mock.module(name, () => originals[index]));
  for (const name of ['init', 'saveMeetingMetadata', 'setFolder', 'markRecordingSaved', 'saveTranscript', 'deleteMeeting']) {
    if (name in service) Object.assign(indexedDBService, { [name]: service[name as keyof typeof service] });
    else Reflect.deleteProperty(indexedDBService, name);
  }
  globalThis.sessionStorage = originalStorage;
  globalThis.document = originalDocument;
});

const handlers = new Map<string, Set<(event: { payload: unknown }) => void>>();
const send = (name: string, payload: unknown = {}) => { for (const handler of [...handlers.get(name) ?? []]) handler({ payload }); };
const emit = (name: string, payload?: unknown) => act(async () => { send(name, payload); });
const stateRequests = mock(() => {});
/** The state of the recording is answered after this */
let answered: Promise<void>;
let isRecording = false;
let folder = '/rec/Secret talk';
/** The name of the recording is known after this */
let named: Promise<void>;
mock.module('@tauri-apps/api/core', () => ({
  ...originals[0],
  invoke: async (command: string) => {
    if (command === 'get_recording_meeting_name') return named.then(() => 'Secret talk');
    if (command === 'get_meeting_folder_path') return folder;
    if (command === 'get_transcript_history') return [];
    stateRequests();
    const answer = { is_recording: isRecording, is_paused: false, is_active: isRecording, recording_duration: 5, active_duration: 5 };
    await answered;
    return answer;
  },
}));
mock.module('@tauri-apps/api/event', () => ({
  ...originals[1],
  listen: async (name: string, handler: (event: { payload: unknown }) => void) => {
    if (!handlers.has(name)) handlers.set(name, new Set());
    handlers.get(name)!.add(handler);
    return () => { handlers.get(name)!.delete(handler); };
  },
}));
const info = mock((_title: string, _options?: unknown) => {});
const warning = mock((_title: string, _options?: { description?: string; id?: string; duration?: number }) => {});
const dismiss = mock((_id?: string) => {});
mock.module('sonner', () => ({ ...originals[2], toast: { info, warning, error() {}, dismiss } }));

/** What would be offered for recovery */
const saved = new Map<string, Record<string, unknown>>();
Object.assign(indexedDBService, {
  init: async () => {},
  saveMeetingMetadata: async (meeting: { meetingId: string }) => { saved.set(meeting.meetingId, meeting); },
  setFolder: async (id: string, folderPath: string) => { if (saved.has(id)) saved.set(id, { ...saved.get(id), folderPath }); },
  markRecordingSaved: async (folderPath: string | null, id: string | null) => {
    const found = recordingsIn([...saved.values()] as never, folderPath, id).map(({ meetingId }) => meetingId);
    for (const meetingId of found) saved.delete(meetingId);
    return found;
  },
  saveTranscript: async (_id: string, line: Record<string, unknown>) => { lines.push(line); },
  deleteMeeting: async (id: string) => { saved.delete(id); },
});
const lines: Array<Record<string, unknown>> = [];
const session = new Map<string, string>();
const { RecordingStateProvider, RecordingStatus, useRecordingState } = await import('../../src/contexts/RecordingStateContext');
const { TranscriptProvider, useTranscripts } = await import('../../src/contexts/TranscriptContext');

let view: ReactTestRenderer;
let state: ReturnType<typeof useRecordingState>;
let transcripts: ReturnType<typeof useTranscripts>;
function Status() {
  state = useRecordingState();
  transcripts = useTranscripts();
  return null;
}
beforeEach(async () => {
  isRecording = false;
  folder = '/rec/Secret talk';
  named = answered = Promise.resolve();
  saved.clear();
  session.clear();
  for (const message of [info, warning, dismiss]) message.mockClear();
  globalThis.sessionStorage = {
    getItem: (key: string) => session.get(key) ?? null,
    setItem: (key: string, value: string) => { session.set(key, value); },
    removeItem: (key: string) => { session.delete(key); },
  } as Storage;
  await act(async () => {
    view = create(<RecordingStateProvider><TranscriptProvider><Status /></TranscriptProvider></RecordingStateProvider>);
  });
});
afterEach(async () => { await act(async () => view.unmount()); });

const wait = (ms: number) => act(async () => { await new Promise((resolve) => setTimeout(resolve, ms)); });
const say = async (sequence_id: number) => {
  await emit('transcript-update', { sequence_id, text: 'secret', timestamp: '00:01', chunk_start_time: 1, is_partial: false, confidence: 1 });
  await wait(20);
};

test('nothing of a discarded recording stays', async () => {
  isRecording = true;
  await emit('recording-started');
  await say(1);
  expect(transcripts.transcripts).toHaveLength(1);
  expect(saved.size).toBe(1);
  session.set('last_recording_folder_path', '/rec/Secret talk');

  isRecording = false;
  await emit('recording-cancelled');
  expect(state).toMatchObject({ status: RecordingStatus.IDLE, isRecording: false, isActive: false, activeDuration: null });
  expect(transcripts.transcripts).toEqual([]);
  expect(transcripts.currentMeetingId).toBeNull();
  expect(saved.size).toBe(0);
  expect(session.size).toBe(0);
  expect(info).not.toHaveBeenCalled();
  await emit('recording-discarded', { trashed: true });
  expect(info.mock.calls).toEqual([['Recording discarded', { description: 'Its files are in the Trash.' }]]);

  // The state is not asked for any more
  stateRequests.mockClear();
  await wait(600);
  expect(stateRequests).not.toHaveBeenCalled();
});

test('sound that is not saved is told on every page until it is', async () => {
  await emit('recording-storage-problem', 'Disk full');
  expect(warning.mock.calls[0]).toEqual(['Disk full', { id: 'recording-storage', duration: Infinity }]);
  await emit('recording-storage-problem', null);
  expect(warning).toHaveBeenCalledTimes(1);
  expect(dismiss).toHaveBeenCalledWith('recording-storage');
});

test('where a phrase was heard is not a speaker that would be saved', async () => {
  isRecording = true;
  await emit('recording-started');
  await emit('transcript-update', { sequence_id: 1, text: 'Hello', source: 'system', timestamp: '00:01', chunk_start_time: 1, is_partial: false, confidence: 1 });
  await wait(20);
  expect(transcripts.transcripts[0].source).toBe('system');
  expect(transcripts.transcripts[0].speaker).toBeUndefined();
  expect(lines.at(-1)).toMatchObject({ text: 'Hello', sequence_id: 1 });
  expect(lines.at(-1)!.source).toBeUndefined();
});

test('what arrives late does not bring the recording back', async () => {
  isRecording = true;
  await emit('recording-started');
  let answer = () => {};
  answered = new Promise((resolve) => { answer = resolve; });
  stateRequests.mockClear();
  await wait(550);
  expect(stateRequests).toHaveBeenCalled();
  await emit('recording-cancelled');
  await act(async () => { answer(); });
  await say(2);
  expect(state.isRecording).toBe(false);
  expect(transcripts.transcripts).toEqual([]);

  await emit('recording-started');
  await say(1);
  expect(transcripts.transcripts).toHaveLength(1);
});

test('a recording discarded at its very start is not stored afterwards', async () => {
  let name = () => {};
  named = new Promise((resolve) => { name = resolve; });
  await act(async () => { send('recording-started'); send('recording-cancelled'); });
  await act(async () => { name(); });
  expect(saved.size).toBe(0);
  expect(state.status).toBe(RecordingStatus.IDLE);
});

test('a folder that is not in the Trash is told', async () => {
  await emit('recording-discarded', { trashed: false });
  expect(warning.mock.calls[0][1]?.description).toContain('stay in their folder');
  await emit('recording-discarded', { trashed: null });
  expect(info.mock.calls).toEqual([['Recording discarded', { description: undefined }]]);
});

test('after a reload the recording is known from the session', async () => {
  saved.set('meeting-1', { meetingId: 'meeting-1' });
  saved.set('meeting-0', { meetingId: 'meeting-0' });
  session.set('indexeddb_current_meeting_id', 'meeting-1');
  await emit('recording-cancelled');
  expect([...saved.keys()]).toEqual(['meeting-0']);
});

test('a recording that is saved while the next one runs is the one that is not offered any more', async () => {
  const start = async (at: number, name: string) => {
    folder = `/rec/${name}`;
    const now = spyOn(Date, 'now').mockImplementation(() => at);
    await emit('recording-started');
    now.mockRestore();
  };
  await start(1, 'First');
  const saveFirst = transcripts.markMeetingAsSaved;
  await start(2, 'Second');
  await act(async () => { await saveFirst('/rec/First'); });
  expect([...saved.keys()]).toEqual(['meeting-2']);
  // The second one is still known, and a function from before it saves it as well
  expect(transcripts.currentMeetingId).toBe('meeting-2');
  await act(async () => { await saveFirst('/rec/Second'); });
  expect([...saved.keys()]).toEqual([]);
  expect(transcripts.currentMeetingId).toBeNull();
});

test('a recording that was noted twice is not offered any more, and one without a folder is known by its ID', () => {
  const meeting = (meetingId: string, folderPath?: string) => ({ meetingId, folderPath }) as never;
  const marked = (all: never[], folderPath: string | null, id: string | null) => recordingsIn(all, folderPath, id).map(({ meetingId }) => meetingId);
  expect(marked([meeting('a', '/1'), meeting('b', '/1'), meeting('c')], '/1', 'c')).toEqual(['a', 'b']);
  expect(marked([meeting('a'), meeting('b', '/2')], '/1', 'a')).toEqual(['a']);
  expect(marked([meeting('a'), meeting('b', '/2')], '/1', 'b')).toEqual([]);
  expect(marked([meeting('b', '/2')], null, 'b')).toEqual(['b']);
});
