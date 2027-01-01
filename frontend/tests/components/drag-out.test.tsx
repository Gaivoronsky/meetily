import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const modules = ['@tauri-apps/api/core', 'sonner', '../../src/hooks/usePlatform', '../../src/hooks/useMeetingCards', 'next/link'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
const originalDocument = Object.getOwnPropertyDescriptor(globalThis, 'document');
afterAll(() => { modules.forEach((name, index) => mock.module(name, () => originals[index])); });

let summary: unknown;
let platform = 'macos';
const invoke = mock(async (command: string, _args?: Record<string, any>): Promise<unknown> => {
  if (command === 'api_get_meeting_transcripts') return { transcripts: [{ text: 'Shall we begin?', timestamp: '', audio_start_time: 1, speaker: 'spk_0' }], total_count: 1 };
  if (command === 'get_meeting_speakers') return [{ key: 'spk_0', name: 'Anna', seconds: 5, person_id: 'person-a' }];
  if (command === 'get_meeting_tasks') return { tasks: [], search: { state: 'done' } };
  if (command === 'api_get_summary') return { status: 'completed', data: summary };
  return null;
});
const showError = mock((_title: string, _options?: { description?: string }) => {});
mock.module(modules[0], () => ({ ...originals[0], invoke }));
mock.module(modules[1], () => ({ ...originals[1], toast: { error: showError } }));
mock.module(modules[2], () => ({ ...originals[2], usePlatform: () => platform }));
mock.module(modules[3], () => ({ ...originals[3], useMeetingCards: () => ({ cards: [] }) }));
mock.module(modules[4], () => ({ default: (props: React.ComponentProps<'a'>) => <a {...props} /> }));
const { MeetingHeader } = await import('../../src/components/MeetingDetails/MeetingHeader');
const { MeetingLink } = await import('../../src/components/Meetings/MeetingLink');
const { filesFromOutside } = await import('../../src/lib/dragOut');

let view: ReactTestRenderer;
const header = (onDragOut?: () => void) => act(async () => {
  view = create(
    <MeetingHeader meeting={{ id: 'm', created_at: '2026-12-28T10:00:00Z' }} title="Weekly" onRename={async () => {}} onDragOut={onDragOut} speakers={[]}>{null}</MeetingHeader>,
  );
});
const handles = () => view.root.findAll((node) => node.type === 'span' && node.props.draggable === true);
/** Whether the page still drags by itself */
const drag = async (node: { props: Record<string, any> }) => {
  let isByPage = true;
  await act(async () => { node.props.onDragStart({ preventDefault: () => { isByPage = false; } }); });
  return isByPage;
};
const row = async () => {
  await act(async () => {
    view = create(<MeetingLink meeting={{ id: 'm', title: 'Weekly', started: '2026-12-28T10:00:00Z' }} onOpen={() => {}} />);
  });
  return view.root.findByType('a');
};
const dragged = () => invoke.mock.calls.filter(([command]) => command === 'drag_meeting').map(([, args]) => args);

beforeEach(() => {
  platform = 'macos';
  summary = { markdown: 'All is well.' };
  invoke.mockClear();
  showError.mockClear();
  Object.defineProperty(globalThis, 'document', { configurable: true, value: { documentElement: { dataset: { platform: 'macos' } } } });
});
afterEach(async () => {
  await act(async () => { view?.unmount(); });
  if (originalDocument) Object.defineProperty(globalThis, 'document', originalDocument);
  else Reflect.deleteProperty(globalThis, 'document');
});

test('the title has a handle for the mouse, and the window does not move with it', async () => {
  const onDragOut = mock(() => {});
  await header(onDragOut);
  expect(handles()[0].props['data-tauri-drag-region']).toBe('false');
  expect(await drag(handles()[0])).toBe(false);
  expect(onDragOut).toHaveBeenCalledTimes(1);

  await header();
  expect(handles()).toHaveLength(0);
  platform = 'windows';
  await header(onDragOut);
  expect(handles()).toHaveLength(0);
});

test('a meeting in a list is dragged with the summary that is saved', async () => {
  expect(await drag(await row())).toBe(false);
  const [file] = dragged();
  expect(file!.title).toBe('Weekly');
  expect(file!.text).toMatch(/^# Weekly\n\n.*2026.*\n\n## Summary\n\nAll is well\.\n\n## Transcript\n\n\[00:01\] Anna: Shall we begin\?\n$/);

  invoke.mockClear();
  summary = null;
  await drag(await row());
  expect(dragged()[0]!.text).not.toContain('## Summary');
});

test('a file without its summary is not given away silently', async () => {
  summary = { summary_json: [{ content: 'Only the editor can read this' }] };
  await drag(await row());
  expect(dragged()).toHaveLength(0);
  expect(showError.mock.calls[0][1]!.description).toContain('Open the meeting');
});

test('on other systems the link stays a link', async () => {
  document.documentElement.dataset.platform = 'linux';
  expect(await drag(await row())).toBe(true);
  expect(invoke).not.toHaveBeenCalled();
});

test('only files of others are offered for import, and not its own, a text or a link', () => {
  expect(filesFromOutside(['/Users/me/meeting.mp3', 'C:\\Meetings\\talk.wav'])).toHaveLength(2);
  expect(filesFromOutside(['/private/var/folders/x/T/tandem-drag/meeting-1/Weekly.md'])).toEqual([]);
  // As Tauri tells of a text on macOS, and of a link on Linux
  for (const paths of [undefined, [], ['https://example.com/talk.mp3']]) expect(filesFromOutside(paths)).toEqual([]);
});
