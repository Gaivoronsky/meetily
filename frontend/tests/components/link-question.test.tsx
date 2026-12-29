import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const modules = ['@tauri-apps/api/core', '@tauri-apps/api/event', 'sonner', '../../src/components/ui/dialog'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
const [realSetTimeout, realClearTimeout] = [globalThis.setTimeout, globalThis.clearTimeout];
afterAll(() => { modules.forEach((name, index) => mock.module(name, () => originals[index])); });

/** What Rust waits for */
let wish: string | null;
let failure: string | null;
const answers = mock((_allowed: boolean) => {});
const showError = mock((_title: string, _options?: unknown) => {});
const events = new Map<string, () => void>();
mock.module(modules[0], () => ({
  ...originals[0],
  invoke: async (command: string, args?: { allowed: boolean }) => {
    if (command === 'get_link_question') return wish;
    if (command !== 'answer_link_question') throw new Error(`Unexpected command: ${command}`);
    wish = null;
    answers(args!.allowed);
    if (failure) throw failure;
  },
}));
mock.module(modules[1], () => ({
  ...originals[1],
  listen: async (name: string, handler: () => void) => {
    events.set(name, handler);
    return () => { events.delete(name); };
  },
}));
mock.module(modules[2], () => ({ ...originals[2], toast: { error: showError } }));
// The real dialog needs a browser to open
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;
function Dialog({ open, children }: { open: boolean; onOpenChange: (open: boolean) => void; children: React.ReactNode }) { return open ? <>{children}</> : null; }
mock.module(modules[3], () => ({ ...originals[3], Dialog, DialogContent: Pass, DialogHeader: Pass, DialogTitle: Pass, DialogDescription: Pass, DialogFooter: Pass }));
const { LinkQuestion } = await import('../../src/components/LinkQuestion');

let view: ReactTestRenderer;
/** The one that makes the buttons work */
let timer: (() => void) | null;
const show = () => act(async () => { view = create(<LinkQuestion />); });
const link = (next: string) => act(async () => { wish ??= next; events.get('link-question')!(); });
const wait = () => act(async () => { timer?.(); });
const button = (label: string) => view.root.findAllByType('button').find(({ props }) => props.children === label);
const click = (label: string) => act(async () => { button(label)!.props.onClick(); });
const close = () => act(async () => { view.root.findByType(Dialog).props.onOpenChange(false); });
const text = () => JSON.stringify(view.toJSON());

beforeEach(() => {
  [wish, failure, timer] = [null, null, null];
  answers.mockClear();
  showError.mockClear();
  Object.defineProperty(globalThis, 'window', { configurable: true, value: new EventTarget() });
  globalThis.setTimeout = ((action: () => void, time?: number, ...rest: unknown[]) => {
    if (time !== 1000) return realSetTimeout(action, time, ...rest);
    timer = action;
    return action;
  }) as unknown as typeof setTimeout;
  globalThis.clearTimeout = ((id: any) => { if (id === timer) timer = null; else realClearTimeout(id); }) as typeof clearTimeout;
});
afterEach(async () => {
  await act(async () => { view.unmount(); });
  [globalThis.setTimeout, globalThis.clearTimeout] = [realSetTimeout, realClearTimeout];
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow); else delete (globalThis as any).window;
});

test('nothing is asked without a link', async () => {
  await show();
  expect(view.toJSON()).toBeNull();
});

test('the question says what the link wants, and one click answers it', async () => {
  await show();
  await link('make the mode “Mail” active');
  expect(text()).toContain('make the mode “Mail” active');
  await wait();
  await click('Allow');
  expect(answers.mock.calls).toEqual([[true]]);
  expect(view.toJSON()).toBeNull();
});

test('a link from before the page was there is asked about too', async () => {
  wish = 'start a dictation';
  await show();
  expect(text()).toContain('start a dictation');
});

test('a click that was meant for a web page is no answer', async () => {
  await show();
  await link('start a dictation');
  expect([button('Allow')!.props.disabled, button("Don't allow")!.props.disabled]).toEqual([true, true]);
  await click('Allow');
  await close();
  expect(answers).not.toHaveBeenCalled();
  expect(text()).toContain('start a dictation');
  await wait();
  // The user was somewhere else, and a page has brought Meetily to the front again
  await act(async () => { window.dispatchEvent(new Event('focus')); });
  await click('Allow');
  expect(answers).not.toHaveBeenCalled();
  await wait();
  await click('Allow');
  expect(answers.mock.calls).toEqual([[true]]);
});

test.each(["Don't allow", 'Esc or the cross'])('a refusal is kept: %s', async (way) => {
  await show();
  await link('start a dictation');
  await wait();
  await (way === "Don't allow" ? click(way) : close());
  expect(answers.mock.calls).toEqual([[false]]);
  expect(view.toJSON()).toBeNull();
});

test('an answer that was not saved is told', async () => {
  await show();
  await link('start a dictation');
  await wait();
  failure = 'The disk is full';
  await click('Allow');
  expect(showError).toHaveBeenCalledWith('Could not save the answer', { description: 'The disk is full' });
});
