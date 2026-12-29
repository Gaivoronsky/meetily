import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, spyOn, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originalCore = { ...await import('@tauri-apps/api/core') };
const saved: Array<{ meetingId: string; title: string }> = [];
const invoke = mock(async (command: string, args?: any): Promise<unknown> => {
  if (command === 'calendar_event_for_recording') return { title: 'Weekly sync', attendees: ['Anna'] };
  if (command === 'api_save_transcript') return { meeting_id: `saved ${args.meetingTitle}` };
  if (command === 'keep_calendar_event') saved.push({ meetingId: args.meetingId, title: args.event.title });
  return null;
});
const mockCore = () => mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
mockCore();
const { indexedDBService } = await import('../../src/services/indexedDBService');
const { rememberRecordingEvent } = await import('../../src/lib/calendarEvent');
const { useTranscriptRecovery } = await import('../../src/hooks/useTranscriptRecovery');
afterAll(() => { mock.module('@tauri-apps/api/core', () => originalCore); });

const HOUR = 3_600_000;
const kept = new Map<string, string>();
const spies: Array<{ mockRestore: () => void }> = [];
let recovery: ReturnType<typeof useTranscriptRecovery>;
let view: ReactTestRenderer;
beforeEach(() => {
  mockCore();
  saved.length = 0;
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
