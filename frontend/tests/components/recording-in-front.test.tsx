import React from 'react';
import { afterAll, afterEach, beforeEach, expect, jest, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const modules = ['@tauri-apps/api/core', 'next/navigation', '../../src/contexts/SettingsContext'];
const originals = await Promise.all(modules.map(async (path) => ({ ...await import(path) })));
afterAll(() => { modules.forEach((path, index) => mock.module(path, () => originals[index])); });

/** What the window shows */
interface Shown { path: string; veil: object | null; section: string | null }
let shown: Shown;
/** What Rust was told, in its order */
let told: boolean[];
let answer: () => Promise<void>;
const fakes = [
  { invoke: async (command: string, { on }: { on: boolean }) => {
    expect(command).toBe('set_recording_in_front');
    await answer();
    told.push(on);
  } },
  { usePathname: () => shown.path },
  { useSettings: () => ({ section: shown.section }) },
];
modules.forEach((path, index) => mock.module(path, () => ({ ...originals[index], ...fakes[index] })));
const { MeetingStageContext } = await import('../../src/contexts/MeetingStageContext');
const { RecordingInFront } = await import('../../src/components/RecordingInFront');

let page: EventTarget & { visibilityState: string; hasFocus: () => boolean };
let isFocused: boolean;
let view: ReactTestRenderer;
const draw = () => <MeetingStageContext.Provider value={{ veil: shown.veil } as any}><RecordingInFront /></MeetingStageContext.Provider>;
const open = () => act(async () => { view = create(draw()); });
const show = (next: Partial<Shown>) => act(async () => {
  shown = { ...shown, ...next };
  view.update(draw());
});
const pass = (ms: number) => act(async () => { jest.advanceTimersByTime(ms); });
const focus = (next: boolean) => act(async () => {
  isFocused = next;
  window.dispatchEvent(new Event(next ? 'focus' : 'blur'));
});
const become = (visibilityState: string) => act(async () => {
  page.visibilityState = visibilityState;
  page.dispatchEvent(new Event('visibilitychange'));
});

const globals = ['window', 'document'].map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const);
beforeEach(() => {
  jest.useFakeTimers();
  [shown, told, isFocused] = [{ path: '/', veil: null, section: null }, [], true];
  answer = async () => {};
  page = Object.assign(new EventTarget(), { visibilityState: 'visible', hasFocus: () => isFocused });
  for (const [name, value] of Object.entries({ window: new EventTarget(), document: page })) {
    Object.defineProperty(globalThis, name, { configurable: true, writable: true, value });
  }
});
afterEach(async () => {
  await act(async () => { view.unmount(); });
  jest.useRealTimers();
  for (const [name, original] of globals) {
    if (original) Object.defineProperty(globalThis, name, original);
    else Reflect.deleteProperty(globalThis, name);
  }
});

test('the recording window makes room at once if Home is in front, before anything is recorded', async () => {
  await open();
  expect(told).toEqual([true]);
  await pass(1000);
  expect(told).toEqual([true]);
});

test('it comes back when another program is in front', async () => {
  await open();
  await focus(false);
  await pass(1000);
  expect(told).toEqual([true, false]);
  await focus(true);
  await pass(1000);
  expect(told).toEqual([true, false, true]);
});

test('nothing comes and goes while the focus changes quickly', async () => {
  await open();
  for (const next of [false, true, false, true]) {
    await focus(next);
    await pass(50);
  }
  await pass(1000);
  expect(told).toEqual([true]);
  // The other way round: the user passes Tandem on the way to another program
  await focus(false);
  await pass(1000);
  await focus(true);
  await pass(50);
  await focus(false);
  await pass(1000);
  expect(told).toEqual([true, false]);
});

test('a window that is hidden or minimized does not wait: a page without a window is slow', async () => {
  await open();
  await focus(false);
  await become('hidden');
  expect(told).toEqual([true, false]);
  // It is there again, but behind another one
  await become('visible');
  await pass(1000);
  expect(told).toEqual([true, false]);
});

test('a page that opens behind another program tells nothing', async () => {
  isFocused = false;
  await open();
  await pass(1000);
  expect(told).toEqual([]);
});

test('only Home and the veil show a recording', async () => {
  shown.path = '/meetings';
  await open();
  expect(told).toEqual([]);
  await show({ path: '/' });
  expect(told).toEqual([true]);
  // The page of the meeting opens under the veil
  await show({ veil: {} });
  await show({ path: '/meeting-details' });
  expect(told).toEqual([true]);
  await show({ veil: null });
  expect(told).toEqual([true, false]);
});

test('the settings lie over the recording, and one of them is about its window', async () => {
  await open();
  await show({ section: 'appearance' });
  expect(told).toEqual([true, false]);
  await show({ section: null });
  expect(told).toEqual([true, false, true]);
});

test('it takes everything back when it goes, and the last word is the last one that Rust hears', async () => {
  let finish = () => {};
  answer = () => new Promise((resolve) => { finish = resolve; });
  await open();
  await act(async () => { view.unmount(); });
  answer = async () => {};
  expect(told).toEqual([]);
  await act(async () => { finish(); });
  expect(told).toEqual([true, false]);
  await focus(false);
  await pass(1000);
  expect(told).toEqual([true, false]);
});

test('an error does not end it', async () => {
  const log = console.error;
  console.error = () => {};
  answer = async () => { throw new Error('No answer'); };
  await open();
  answer = async () => {};
  await show({ path: '/meetings' });
  console.error = log;
  expect(told).toEqual([false]);
});
