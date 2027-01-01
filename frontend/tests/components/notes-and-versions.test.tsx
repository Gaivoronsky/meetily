import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const paths = ['@tauri-apps/api/core', '../../src/components/ui/dropdown-menu'];
const originals = await Promise.all(paths.map(async (path) => [path, { ...await import(path) }] as const));
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });

let stored: Record<string, string>;
let failure: string | null;
/** What the calendar says about a recording that begins */
let event: { title: string; attendees: string[] } | null;
let versions: Array<{ id: number; created_at: string; beginning: string }>;
const invoke = mock(async (command: string, args: any): Promise<unknown> => {
  if (failure) throw failure;
  if (command === 'get_meeting_notes') return stored[args.meetingId] ?? '';
  if (command === 'save_meeting_notes') stored[args.meetingId] = args.notes;
  if (command === 'calendar_event_for_recording') return event;
  if (command === 'get_summary_versions') return versions;
  if (command === 'restore_summary_version') { versions = versions.filter(({ id }) => id !== args.id); return { markdown: `Version ${args.id}` }; }
  return null;
});
mock.module('@tauri-apps/api/core', () => ({ invoke }));
const Box = ({ children }: any) => <div>{children}</div>;
mock.module('../../src/components/ui/dropdown-menu', () => ({
  ...originals[1][1], DropdownMenu: Box, DropdownMenuTrigger: Box, DropdownMenuContent: Box, DropdownMenuLabel: Box,
  DropdownMenuItem: ({ children, onClick }: any) => <button role="menuitem" onClick={onClick}>{children}</button>,
}));
const { NotesPanel } = await import('../../src/components/MeetingDetails/NotesPanel');
const { SummaryVersionsMenu } = await import('../../src/components/MeetingDetails/SummaryVersionsMenu');
const { readRecordingNotes, keepRecordingNotes, saveRecordingNotes } = await import('../../src/lib/recordingNotes');
const { forgetRecordingEvent, rememberRecordingEvent, saveRecordingEvent } = await import('../../src/lib/calendarEvent');

let view: ReactTestRenderer;
const field = () => view.root.findByType('textarea').props;
const type = (text: string) => act(async () => { field().onChange({ target: { value: text } }); });
const saves = () => invoke.mock.calls.filter(([command]) => command === 'save_meeting_notes').length;
const kept = new Map<string, string>();
beforeEach(() => {
  [stored, failure, versions, event] = [{ a: 'Ask Anna' }, null, [], { title: 'Weekly sync', attendees: ['Anna'] }];
  kept.clear();
  (globalThis as any).localStorage = {
    getItem: (key: string) => kept.get(key) ?? null, setItem: (key: string, value: string) => kept.set(key, value), removeItem: (key: string) => kept.delete(key),
  };
  invoke.mockClear();
});
afterEach(async () => { await act(async () => view?.unmount()); });

test('notes are saved on the way out, for the meeting they are about', async () => {
  await act(async () => { view = create(<NotesPanel meetingId="a" />); });
  expect(field().value).toBe('Ask Anna');
  // Who reads them
  expect(JSON.stringify(view.toJSON())).toContain('The models that write the summary and look for tasks get them, so both can mention them.');
  await type('Ask Anna and Boris');
  await act(async () => { view.update(<NotesPanel meetingId="b" />); });
  expect(stored).toEqual({ a: 'Ask Anna and Boris' });
  expect(field().value).toBe('');
  await act(async () => { field().onBlur(); });
  expect(saves()).toBe(1);
});

test('notes that could not be loaded are not written over, and a failed save can be repeated', async () => {
  failure = 'locked';
  await act(async () => { view = create(<NotesPanel meetingId="a" />); });
  expect(field().disabled).toBe(true);
  failure = null;
  await act(async () => { view.root.findByType('button').props.onClick(); });
  expect(field().value).toBe('Ask Anna');
  failure = 'full';
  await type('New');
  await act(async () => { field().onBlur(); });
  expect(JSON.stringify(view.toJSON())).toContain('not saved');
  failure = null;
  await act(async () => { view.root.findByType('button').props.onClick(); });
  expect(stored.a).toBe('New');
  expect(view.root.findAllByType('button')).toHaveLength(0);
});

test('the notes of a recording go to its meeting, and stay if that fails', async () => {
  keepRecordingNotes('Budget');
  failure = 'full';
  await expect(saveRecordingNotes('m')).rejects.toBe('full');
  expect(readRecordingNotes()).toBe('Budget');
  failure = null;
  await saveRecordingNotes('m');
  expect([stored.m, readRecordingNotes()]).toEqual(['Budget', '']);
  await saveRecordingNotes('m');
  expect(saves()).toBe(2);
});

test('the event of a recording goes to its meeting once, and stays if that fails', async () => {
  await rememberRecordingEvent();
  failure = 'locked';
  await expect(saveRecordingEvent('m')).rejects.toBe('locked');
  failure = null;
  expect(await saveRecordingEvent('m')).toBe('Weekly sync');
  expect(invoke).toHaveBeenLastCalledWith('keep_calendar_event', { meetingId: 'm', event });
  invoke.mockClear();
  expect(await saveRecordingEvent('n')).toBeNull();
  expect(invoke).not.toHaveBeenCalled();
});

test('a recovered recording gets only its own event, not that of a later one', async () => {
  await rememberRecordingEvent();
  const startedAt = Date.now();
  expect(await saveRecordingEvent('older', startedAt - 3_600_000)).toBeNull();
  expect(invoke.mock.calls.map(([command]) => command)).not.toContain('keep_calendar_event');
  expect(await saveRecordingEvent('last', startedAt + 500)).toBe('Weekly sync');
});

test('the event of an earlier or discarded recording does not come back', async () => {
  await rememberRecordingEvent();
  event = null;
  await rememberRecordingEvent();
  expect(await saveRecordingEvent('m')).toBeNull();
  event = { title: '', attendees: ['Anna'] };
  await rememberRecordingEvent();
  forgetRecordingEvent();
  expect(await saveRecordingEvent('m')).toBeNull();
  await rememberRecordingEvent();
  failure = 'no calendar';
  await expect(rememberRecordingEvent()).rejects.toBe('no calendar');
  failure = null;
  expect(await saveRecordingEvent('m')).toBeNull();
});

test('an earlier summary comes back', async () => {
  const onRestore = mock((_summary: unknown) => {});
  const menu = (isDirty: boolean, revision: number) => <SummaryVersionsMenu meetingId="a" revision={revision} isDirty={isDirty} onRestore={onRestore} />;
  await act(async () => { view = create(menu(false, 0)); });
  expect(view.toJSON()).toBeNull();
  versions = [{ id: 2, created_at: '2026-12-29T10:00:00Z', beginning: 'Two' }, { id: 1, created_at: '2026-12-29T09:00:00Z', beginning: '' }];
  await act(async () => { view.update(menu(true, 1)); });
  const items = () => view.root.findAllByProps({ role: 'menuitem' });
  expect(items()).toHaveLength(2);
  expect(view.root.findAllByProps({ 'aria-label': 'Earlier summaries' })[0].props.disabled).toBe(true);
  await act(async () => { items()[0].props.onClick(); });
  expect(onRestore.mock.calls).toEqual([[{ markdown: 'Version 2' }]]);
  expect(items()).toHaveLength(1);
});
