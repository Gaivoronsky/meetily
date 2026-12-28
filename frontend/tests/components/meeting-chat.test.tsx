import React from 'react';
import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originalCore = { ...await import('@tauri-apps/api/core') };
const originalEvent = { ...await import('@tauri-apps/api/event') };
const originalToast = { ...await import('sonner') };
const originalDialog = { ...await import('../../src/components/ui/dialog') };
afterAll(() => {
  mock.module('@tauri-apps/api/core', () => originalCore);
  mock.module('@tauri-apps/api/event', () => originalEvent);
  mock.module('sonner', () => originalToast);
  mock.module('../../src/components/ui/dialog', () => originalDialog);
});

type Exchange = { question: string; answer: string; model: string };
let chat: { exchanges: Exchange[]; pending: { question: string; answer: string } | null };
let finish: (result: boolean | Error) => void;
let report: (event: { payload: { meeting_id: string; answer: string | null } }) => void;
const invoke = mock((command: string, _args?: unknown): Promise<unknown> => {
  if (command === 'get_meeting_chat') return Promise.resolve(structuredClone(chat));
  if (command === 'ask_meeting') {
    return new Promise((resolve, reject) => {
      finish = (result) => (result instanceof Error ? reject(result.message) : resolve(result));
    });
  }
  if (command === 'clear_meeting_chat') chat.exchanges = [];
  return Promise.resolve(null);
});
const showError = mock((_title: string, _options?: { description?: string }) => {});
mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
mock.module('@tauri-apps/api/event', () => ({
  ...originalEvent, listen: async (_event: string, handler: typeof report) => { report = handler; return () => {}; },
}));
mock.module('sonner', () => ({ ...originalToast, toast: { error: showError } }));
// The real dialog needs a browser
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;
mock.module('../../src/components/ui/dialog', () => ({
  Dialog: ({ open, children }: { open: boolean; children?: React.ReactNode }) => (open ? <>{children}</> : null),
  DialogContent: Pass, DialogDescription: Pass, DialogFooter: Pass, DialogHeader: Pass, DialogTitle: Pass,
}));
const { ChatPanel } = await import('../../src/components/MeetingDetails/ChatPanel');
const { Select } = await import('../../src/components/ui/select');

let view: ReactTestRenderer;
const text = () => JSON.stringify(view.toJSON());
const input = () => view.root.findByType('textarea');
const calls = (command: string) => invoke.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
const press = (key: Record<string, unknown> = {}) => act(async () => {
  input().props.onKeyDown({ key: 'Enter', shiftKey: false, nativeEvent: { isComposing: false }, preventDefault() {}, ...key });
});
const type = (value: string) => act(async () => { input().props.onChange({ target: { value } }); });
const progress = (meeting_id: string, answer: string | null) =>
  act(async () => { report({ payload: { meeting_id, answer } }); });
async function open() {
  await act(async () => { view = create(<ChatPanel meetingId="m" defaultModel="opus" isOpen />); });
}
beforeEach(() => {
  chat = { exchanges: [], pending: null };
  invoke.mockClear();
  showError.mockClear();
});

test('an answer appears while it is written and stays when it is saved', async () => {
  await open();
  await type('  When is the release? ');
  await press();
  expect(calls('ask_meeting')).toEqual([{ meetingId: 'm', question: 'When is the release?', model: 'opus' }]);
  expect(input().props.value).toBe('');
  expect(text()).toContain('Claude is reading the meeting');

  await progress('other', 'Wrong meeting');
  await progress('m', 'On **Mon');
  expect(text()).toContain('On **Mon');
  expect(text()).not.toContain('Wrong meeting');

  await type('Next question');
  await press();
  expect(calls('ask_meeting')).toHaveLength(1);

  chat.exchanges = [{ question: 'When is the release?', answer: 'On **Monday**', model: 'opus' }];
  await act(async () => { finish(true); });
  expect(view.root.findByType('strong').props.children).toBe('Monday');
  expect(input().props.value).toBe('Next question');
});

test('the chosen model is used', async () => {
  await open();
  await act(async () => { view.root.findByType(Select).props.onValueChange('haiku'); });
  await type('Who?');
  await press();
  expect(calls('ask_meeting')[0]).toMatchObject({ model: 'haiku' });
  await act(async () => { finish(true); });
});

test('a question without an answer returns to the input', async () => {
  await open();
  for (const [result, errors] of [[new Error('Claude Code is not signed in.'), 1], [false, 1]] as const) {
    await type('Who?');
    await press();
    await act(async () => { finish(result); });
    expect(input().props.value).toBe('Who?');
    expect(showError).toHaveBeenCalledTimes(errors);
  }
  expect(showError.mock.calls[0][1]?.description).toBe('Claude Code is not signed in.');
});

test('an answer that was started before the meeting was opened is shown', async () => {
  chat.pending = { question: 'Who?', answer: 'An' };
  await open();
  await progress('m', 'Anna');
  expect(text()).toContain('Anna');
  chat = { exchanges: [{ question: 'Who?', answer: 'Anna, at [01:10]', model: 'opus' }], pending: null };
  await progress('m', null);
  expect(text()).toContain('Anna, at [01:10]');
});

test('Shift+Enter, an input method and an empty question do not send', async () => {
  await open();
  await press();
  await type('Who?');
  await press({ shiftKey: true });
  await press({ nativeEvent: { isComposing: true } });
  expect(calls('ask_meeting')).toHaveLength(0);
});

test('an answer cannot load a picture or link to a page', async () => {
  chat.exchanges = [{ question: '?', answer: '![x](https://example.com/a.png) [link](https://example.com)', model: 'opus' }];
  await open();
  expect(view.root.findAllByType('img')).toHaveLength(0);
  expect(view.root.findAllByType('a')).toHaveLength(0);
  expect(text()).toContain('link');
});

test('the chat is deleted only after a confirmation', async () => {
  chat.exchanges = [{ question: 'Who?', answer: 'Anna', model: 'opus' }];
  await open();
  await act(async () => { view.root.findByProps({ title: 'Delete the chat', variant: 'ghost' }).props.onClick(); });
  expect(calls('clear_meeting_chat')).toHaveLength(0);
  await act(async () => {
    view.root.find((node) => node.type === 'button' && node.props.children === 'Delete').props.onClick();
  });
  expect(calls('clear_meeting_chat')).toEqual([{ meetingId: 'm' }]);
  expect(text()).toContain('Ask Claude about this meeting');
});
