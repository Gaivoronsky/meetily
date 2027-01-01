import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originals = await Promise.all([
  '@tauri-apps/api/core', 'next/navigation', 'sonner', '../../src/components/ui/dialog',
  '../../src/components/Sidebar/SidebarProvider',
].map(async path => [path, { ...await import(path) }] as const));
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });

let answer: (command: string, args: any) => Promise<unknown> = async () => null;
/** The samples of voices, see lib/voices.ts */
let voices: () => unknown = () => [];
const invoke = mock((command: string, args: any) => answer(command, args));
mock.module('@tauri-apps/api/core', () => ({ invoke: async (command: string, args: any) => (command === 'get_voices' ? voices() : invoke(command, args)) }));
let pathname = '/meetings';
const push = mock((_path: string) => {});
mock.module('next/navigation', () => ({ usePathname: () => pathname, useRouter: () => ({ push }) }));
const toast = { success: mock((_text: string) => {}), error: mock((_text: string) => {}) };
mock.module('sonner', () => ({ toast }));
const Box = ({ children }: any) => <div>{children}</div>;
mock.module('../../src/components/ui/dialog', () => ({
  Dialog: ({ open, children }: any) => (open ? <div>{children}</div> : null),
  DialogContent: Box, DialogDescription: Box, DialogFooter: Box, DialogHeader: Box, DialogTitle: Box,
}));
const meetings = [{ id: 'a', title: 'First' }, { id: 'b', title: 'Second' }];
const sidebar = { meetings, setMeetings: mock((_meetings: unknown) => {}), currentMeeting: meetings[0], setCurrentMeeting: mock((_meeting: unknown) => {}) };
mock.module('../../src/components/Sidebar/SidebarProvider', () => ({ useSidebar: () => sidebar }));

const { SpeakerQueueContext } = await import('../../src/contexts/SpeakerQueueContext');
const { useMeetingActions } = await import('../../src/components/Meetings/useMeetingActions');
const { useMeetingSearch } = await import('../../src/components/Meetings/useMeetingSearch');

const skip = mock((_id: string) => {});
let actions: ReturnType<typeof useMeetingActions>;
function Actions() {
  actions = useMeetingActions();
  return actions.dialogs;
}
let search: ReturnType<typeof useMeetingSearch>;
function Search({ text }: { text: string }) {
  search = useMeetingSearch(text);
  return null;
}

let renderer: ReactTestRenderer | undefined;
beforeEach(() => {
  pathname = '/meetings';
  answer = async () => null;
  for (const spy of [invoke, push, skip, toast.success, toast.error, sidebar.setMeetings, sidebar.setCurrentMeeting]) spy.mockClear();
});
afterEach(async () => {
  if (renderer) await act(async () => renderer!.unmount());
  renderer = undefined;
});
const showActions = () => act(async () => {
  renderer = create(<SpeakerQueueContext.Provider value={{ skip } as any}><Actions /></SpeakerQueueContext.Provider>);
});
const press = (label: string) => act(async () => {
  renderer!.root.findAllByType('button').find(({ props }) => props.children === label)!.props.onClick();
});
const rename = async (title: string) => {
  await act(async () => { renderer!.root.findByType('input').props.onChange({ target: { value: title } }); });
  await act(async () => { await renderer!.root.findByType('form').props.onSubmit({ preventDefault() {} }); });
};

test('a new title is saved, shown in the lists and in the open meeting', async () => {
  await showActions();
  await act(async () => actions.startRename(meetings[0]));
  await rename('  ');
  expect(toast.error).toHaveBeenCalledWith('A meeting needs a title');
  expect(invoke).not.toHaveBeenCalled();

  await rename(' Новое имя ');
  expect(invoke).toHaveBeenCalledWith('api_save_meeting_title', { meetingId: 'a', title: 'Новое имя' });
  expect(sidebar.setMeetings).toHaveBeenCalledWith([{ id: 'a', title: 'Новое имя' }, meetings[1]]);
  expect(sidebar.setCurrentMeeting).toHaveBeenCalledWith({ id: 'a', title: 'Новое имя' });
  expect(renderer!.root.findAllByType('form')).toHaveLength(0);
});

test('a title that could not be saved stays in the dialog', async () => {
  answer = async () => { throw new Error('Database is locked'); };
  await showActions();
  await act(async () => actions.startRename(meetings[1]));
  await rename('Draft');
  expect(renderer!.root.findByType('input').props.value).toBe('Draft');
  expect(sidebar.setMeetings).not.toHaveBeenCalled();
});

test('a deleted meeting leaves the list and the queue of speakers', async () => {
  await showActions();
  await act(async () => actions.startDelete(meetings[1]));
  await press('Cancel');
  expect(invoke).not.toHaveBeenCalled();
  await act(async () => actions.startDelete(meetings[1]));
  await press('Delete');
  expect(invoke).toHaveBeenCalledWith('api_delete_meeting', { meetingId: 'b' });
  expect(skip).toHaveBeenCalledWith('b');
  expect(sidebar.setMeetings).toHaveBeenCalledWith([meetings[0]]);
  expect(sidebar.setCurrentMeeting).not.toHaveBeenCalled();
});

test('the question before a meeting is deleted tells that a sample of a voice from it stays', async () => {
  const text = () => JSON.stringify(renderer!.toJSON());
  const stays = 'A sample of a voice that was taken from it stays with the person.';
  // That of the other one is from a meeting that is gone
  const samples = [{ id: '1', person_id: 'p', meeting_id: null, seconds: 20 }, { id: '2', person_id: 'p', meeting_id: 'b', seconds: 20 }];
  let answerList!: (list: unknown) => void;
  voices = () => new Promise((done) => { answerList = done; });
  await showActions();
  await act(async () => { void actions.startDelete(meetings[1]); });
  // Nobody can agree before it is known what stays
  expect(text()).toBe('null');
  await act(async () => answerList(samples));
  expect(text()).toContain(`Delete “Second” with its transcript, summary, notes and tasks from Tandem?`);
  expect(text()).toContain(`${stays} This action cannot be undone.`);
  await press('Cancel');

  // Of two clicks the last one counts, also if its answer comes first
  await act(async () => { void actions.startDelete(meetings[1]); });
  const answerFirst = answerList;
  await act(async () => { void actions.startDelete(meetings[0]); });
  await act(async () => answerList(samples));
  await act(async () => answerFirst(samples));
  expect(text()).toContain(`Delete “First”`);
  expect(text()).not.toContain(stays);
  await press('Cancel');

  // The list cannot be loaded: what was known before says nothing about now
  const complain = console.error;
  console.error = () => {};
  voices = () => { throw 'The voices could not be loaded.'; };
  await act(async () => actions.startDelete(meetings[1]));
  console.error = complain;
  expect(text()).toContain(`Delete “Second”`);
  expect(text()).not.toContain(stays);
  await press('Delete');
  expect(invoke).toHaveBeenCalledWith('api_delete_meeting', { meetingId: 'b' });
  voices = () => [];
});

for (const [page, opened] of [['/meetings', []], ['/meeting-details', ['/meetings']]] as const) {
  test(`deleting the open meeting on ${page} leaves only its own page`, async () => {
    pathname = page;
    await showActions();
    await act(async () => actions.startDelete(meetings[0]));
    await press('Delete');
    expect(sidebar.setCurrentMeeting).toHaveBeenCalledWith({ id: 'intro-call', title: '+ New Call' });
    expect(push.mock.calls.map(([path]) => path)).toEqual([...opened]);
  });
}

test('the search waits for a pause, ignores a late answer and keeps the last one meanwhile', async () => {
  const waiting = new Map<string, (found: unknown) => void>();
  answer = (_command, { query }) => new Promise((resolve) => waiting.set(query, resolve));
  const type = (text: string) => act(async () => { renderer!.update(<Search text={text} />); });
  const pause = () => act(async () => { await Bun.sleep(230); });

  await act(async () => { renderer = create(<Search text="" />); });
  expect(search).toMatchObject({ query: '', isSearching: false, isReady: true });
  await type('б');
  await type(' бюджет ');
  expect(search.isSearching).toBe(true);
  await pause();
  expect([...waiting.keys()]).toEqual(['бюджет']);

  await type('бюджет 2027');
  await pause();
  await act(async () => waiting.get('бюджет 2027')!([{ id: 'a', matchContext: 'бюджет 2027' }]));
  await act(async () => waiting.get('бюджет')!([{ id: 'b', matchContext: 'late' }]));
  expect(search).toMatchObject({ query: 'бюджет 2027', isSearching: false });
  expect([...search.matches.keys()]).toEqual(['a']);

  await type('бюджет 2028');
  expect(search).toMatchObject({ query: 'бюджет 2027', isSearching: true });
  await type('');
  expect(search).toMatchObject({ query: '', isSearching: false });
  expect(search.matches.size).toBe(0);
});

test('a search that was open on the last visit is not ready until its answer comes', async () => {
  answer = async () => [{ id: 'a', matchContext: 'sync' }];
  await act(async () => { renderer = create(<Search text="sync" />); });
  expect(search).toMatchObject({ query: '', isSearching: true, isReady: false });
  await act(async () => { await Bun.sleep(230); });
  expect(search).toMatchObject({ query: 'sync', isSearching: false, isReady: true });
  // From now on the last answer stays while the next one is awaited
  await act(async () => { renderer!.update(<Search text="synch" />); });
  expect(search).toMatchObject({ query: 'sync', isSearching: true, isReady: true });
});

test('a failed search still answers, so that titles can be shown', async () => {
  answer = async () => { throw new Error('Database is locked'); };
  await act(async () => { renderer = create(<Search text="sync" />); });
  await act(async () => { await Bun.sleep(230); });
  expect(search).toMatchObject({ query: 'sync', isSearching: false, error: 'Error: Database is locked' });
});
