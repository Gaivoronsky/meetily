import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, spyOn, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originalCore = { ...await import('@tauri-apps/api/core') };
const saved: Array<{ meetingId: string; title: string }> = [];
/** Meetings that are there already, by their folder */
let meetings: Record<string, string> = {};
let isDatabaseBusy = false;
/** What becomes of the sound of a recording, or the error */
let joining: () => unknown = () => null;
const invoke = mock(async (command: string, args?: any): Promise<unknown> => {
  if (command === 'calendar_event_for_recording') return { title: 'Weekly sync', attendees: ['Anna'] };
  if (command === 'meetings_of_recordings' && isDatabaseBusy) throw new Error('database is locked');
  if (command === 'meetings_of_recordings') return Object.fromEntries(Object.entries(meetings).filter(([folder]) => args.folders.includes(folder)));
  if (command === 'has_audio_checkpoints') return true;
  if (command === 'recover_audio_from_checkpoints') return joining();
  if (command === 'get_meeting_folder_path') return '/last';
  if (command === 'api_save_transcript') return { meeting_id: `saved ${args.meetingTitle}` };
  if (command === 'keep_calendar_event') saved.push({ meetingId: args.meetingId, title: args.event.title });
  if (command === 'api_save_meeting_title') saved.push({ meetingId: args.meetingId, title: args.title });
  return null;
});
const mockCore = () => mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
mockCore();
const { indexedDBService } = await import('../../src/services/indexedDBService');
const { rememberRecordingEvent } = await import('../../src/lib/calendarEvent');
const { keepRecordingTitle } = await import('../../src/lib/recordingTitle');
const { aboutRecovery, useTranscriptRecovery } = await import('../../src/hooks/useTranscriptRecovery');
afterAll(() => { mock.module('@tauri-apps/api/core', () => originalCore); });

const HOUR = 3_600_000;
const kept = new Map<string, string>();
const spies: Array<{ mockRestore: () => void }> = [];
let recovery: ReturnType<typeof useTranscriptRecovery>;
let view: ReactTestRenderer;
beforeEach(() => {
  mockCore();
  saved.length = 0;
  [meetings, isDatabaseBusy, joining] = [{}, false, () => null];
  invoke.mockClear();
  kept.clear();
  (globalThis as any).localStorage = {
    getItem: (key: string) => kept.get(key) ?? null, setItem: (key: string, value: string) => kept.set(key, value), removeItem: (key: string) => kept.delete(key),
  };
  const started: Record<string, number> = { older: Date.now() - HOUR, last: Date.now() };
  const about = { lastUpdated: 1, transcriptCount: 1, savedToSQLite: false, folderPath: '/recording' };
  spies.push(
    spyOn(indexedDBService, 'getMeetingMetadata').mockImplementation(async (meetingId) => ({ ...about, meetingId, title: meetingId, startTime: started[meetingId] })),
    spyOn(indexedDBService, 'getTranscripts').mockImplementation(async (meetingId) => [{ meetingId, text: 'Hello', timestamp: '', confidence: 1, sequenceId: 0, storedAt: 1 }]),
    spyOn(indexedDBService, 'markMeetingSaved').mockImplementation(async () => {}),
  );
});
afterEach(async () => {
  await act(async () => view.unmount());
  for (const spy of spies.splice(0)) spy.mockRestore();
});

test('after two crashes the event goes to the recording that it belongs to', async () => {
  function Page() { recovery = useTranscriptRecovery(); return null; }
  await act(async () => { view = create(<Page />); });
  await rememberRecordingEvent();
  await act(async () => { await recovery.recoverMeeting('older'); });
  expect(saved).toEqual([]);
  await act(async () => { await recovery.recoverMeeting('last'); });
  expect(saved).toEqual([{ meetingId: 'saved last', title: 'Weekly sync' }]);
});

test('a title that was typed wins over the one of the calendar, and goes to its own recording too', async () => {
  const original = Object.getOwnPropertyDescriptor(globalThis, 'sessionStorage');
  Object.defineProperty(globalThis, 'sessionStorage', { configurable: true, value: { getItem: () => 'last' } });
  await open();
  await rememberRecordingEvent();
  keepRecordingTitle('New office');
  if (original) Object.defineProperty(globalThis, 'sessionStorage', original);
  else Reflect.deleteProperty(globalThis, 'sessionStorage');
  await act(async () => { await recovery.recoverMeeting('older'); });
  expect(saved).toEqual([]);
  await act(async () => { await recovery.recoverMeeting('last'); });
  expect(saved).toEqual([{ meetingId: 'saved last', title: 'Weekly sync' }, { meetingId: 'saved last', title: 'New office' }]);
});

const open = async () => {
  function Page() { recovery = useTranscriptRecovery(); return null; }
  await act(async () => { view = create(<Page />); });
};
const savedFolders = () => invoke.mock.calls.filter(([command]) => command === 'api_save_transcript').map(([, args]) => args.folderPath);

test('a recording that is a meeting already is neither offered nor saved again', async () => {
  const recording = (meetingId: string, folderPath?: string) => (
    { meetingId, folderPath, title: meetingId, startTime: 1, lastUpdated: Date.now() - 60_000, transcriptCount: 1, savedToSQLite: false }
  );
  const marked = mock(async () => []);
  spies.push(
    spyOn(indexedDBService, 'getAllMeetings').mockImplementation(async () => [recording('saved', '/recording'), recording('crashed', '/other'), recording('unknown')]),
    spyOn(indexedDBService, 'markRecordingSaved').mockImplementation(marked),
  );
  meetings = { '/recording': 'the meeting' };
  await open();
  await act(async () => { await recovery.checkForRecoverableTranscripts(); });
  expect(recovery.recoverableMeetings.map(({ meetingId }) => meetingId)).toEqual(['crashed', 'unknown']);
  expect(marked.mock.calls as unknown[]).toEqual([['/recording', null]]);
  // Who has lost a recording must not lose the offer too. Before it is saved the question comes again.
  isDatabaseBusy = true;
  await act(async () => { await recovery.checkForRecoverableTranscripts(); });
  expect(recovery.recoverableMeetings).toHaveLength(3);
  await act(async () => { await expect(recovery.recoverMeeting('last')).rejects.toThrow('locked'); });
  isDatabaseBusy = false;
  // It was offered before it was saved
  let result: unknown;
  await act(async () => { result = await recovery.recoverMeeting('last'); });
  expect(result).toEqual({ success: true, meetingId: 'the meeting', wasSaved: true });
  expect(savedFolders()).toEqual([]);
});

test('a recording without a folder does not get the one of another meeting', async () => {
  const about = { lastUpdated: 1, transcriptCount: 1, savedToSQLite: false, title: 'crashed', startTime: 1, meetingId: 'crashed' };
  spies.push(spyOn(indexedDBService, 'getMeetingMetadata').mockImplementation(async () => about));
  await open();
  await act(async () => { await recovery.recoverMeeting('crashed'); });
  meetings = { '/last': 'the meeting' };
  await act(async () => { await recovery.recoverMeeting('crashed'); });
  expect(savedFolders()).toEqual(['/last', null]);
});

test('the parts of the sound are deleted only if the recording was made of them', async () => {
  const kept = 'The sound of the recording could not be put together because the disk is full. Its parts are kept.';
  const answer = (status: string, message = '') => () => ({ status, message, chunk_count: 2, estimated_duration_seconds: 60 });
  const cases: Array<[() => unknown, boolean, { description?: string; warning?: string }]> = [
    [answer('success'), true, { description: 'Transcripts and audio recovered' }],
    [answer('failed', kept), false, { description: 'Transcripts recovered', warning: kept }],
    [() => { throw 'The folder cannot be read'; }, false, { description: 'Transcripts recovered', warning: expect.stringContaining('Its parts are kept in the folder of the meeting') }],
    // Its end was cut off, and nobody can play it
    [answer('partial', 'The end is missing.'), true, { description: 'Transcripts and audio recovered', warning: 'The end is missing.' }],
    [answer('something new', kept), false, { description: 'Transcripts recovered', warning: kept }],
    [answer('none'), false, { description: 'Transcripts recovered (no audio available)' }],
  ];
  await open();
  const error = spyOn(console, 'error').mockImplementation(() => {});
  spies.push(error);
  for (const [answers, isDeleted, texts] of cases) {
    joining = answers;
    invoke.mockClear();
    let result: any;
    await act(async () => { result = await recovery.recoverMeeting('last'); });
    // Its text is a meeting in any case
    expect(result).toMatchObject({ success: true, meetingId: 'saved last' });
    expect(savedFolders()).toEqual(['/recording']);
    expect(invoke.mock.calls.filter(([command]) => command === 'cleanup_checkpoints')).toHaveLength(isDeleted ? 1 : 0);
    expect(aboutRecovery(result)).toEqual(texts);
  }
  expect(aboutRecovery({ success: true, wasSaved: true })).toEqual({});
});
