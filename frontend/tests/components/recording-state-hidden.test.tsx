import { afterAll, afterEach, beforeEach, expect, jest, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const modules = ['@tauri-apps/api/core', '@tauri-apps/api/event'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
afterAll(() => { modules.forEach((name, index) => mock.module(name, () => originals[index])); });

/** What Rust knows. The time goes on with the clock of the test */
let rust: { is_recording: boolean; is_paused: boolean; since: number };
let asked: number;
const handlers = new Map<string, (event: { payload: unknown }) => void>();
mock.module(modules[0], () => ({ ...originals[0], invoke: async (command: string) => {
  expect(command).toBe('get_recording_state');
  asked += 1;
  const time = (Date.now() - rust.since) / 1000;
  const { is_recording, is_paused } = rust;
  return { is_recording, is_paused, is_active: is_recording && !is_paused, recording_duration: is_recording ? time : null, active_duration: is_recording ? is_paused ? 7.5 : time : null };
} }));
mock.module(modules[1], () => ({ ...originals[1], listen: async (name: string, handler: (event: { payload: unknown }) => void) => {
  handlers.set(name, handler);
  return () => { handlers.delete(name); };
} }));
const { RecordingStateProvider, RecordingStatus, useRecordingState } = await import('../../src/contexts/RecordingStateContext');

let page: EventTarget & { visibilityState: string };
let view: ReactTestRenderer | undefined;
let state: ReturnType<typeof useRecordingState>;
let drawn: number;
function Shown() {
  state = useRecordingState();
  drawn += 1;
  return null;
}
const open = () => act(async () => { view = create(<RecordingStateProvider><Shown /></RecordingStateProvider>); });
const become = (visibilityState: string) => act(async () => {
  page.visibilityState = visibilityState;
  page.dispatchEvent(new Event('visibilitychange'));
});
const pass = async (ms: number) => { for (let passed = 0; passed < ms; passed += 100) await act(async () => { jest.advanceTimersByTime(100); }); };
const record = () => { rust = { is_recording: true, is_paused: false, since: Date.now() }; };
const stop = () => { rust = { ...rust, is_recording: false }; };
const emit = (name: string) => act(async () => { handlers.get(name)!({ payload: {} }); });
/** How often Rust is asked in this time */
const questions = async (ms: number) => { asked = 0; await pass(ms); return asked; };

const original = Object.getOwnPropertyDescriptor(globalThis, 'document');
beforeEach(() => {
  jest.useFakeTimers();
  [asked, drawn, view] = [0, 0, undefined];
  rust = { is_recording: false, is_paused: false, since: 0 };
  page = Object.assign(new EventTarget(), { visibilityState: 'visible' });
  Object.defineProperty(globalThis, 'document', { configurable: true, writable: true, value: page });
});
afterEach(async () => {
  await act(async () => view?.unmount());
  jest.useRealTimers();
  if (original) Object.defineProperty(globalThis, 'document', original); else Reflect.deleteProperty(globalThis, 'document');
});

test('a hidden page asks rarely, and knows the time as soon as it is seen', async () => {
  await open();
  record();
  await emit('recording-started');
  expect(await questions(10_000)).toBe(20);
  await become('hidden');
  expect(await questions(60_000)).toBe(6);
  await pass(5000);
  asked = 0;
  await become('visible');
  expect([asked, state.activeDuration]).toEqual([1, 75]);
  expect(await questions(10_000)).toBe(20);
});

test('nothing is drawn again while nothing is different', async () => {
  record();
  await open();
  await pass(1000);
  drawn = 0;
  await pass(10_000);
  expect(drawn).toBe(10);
  rust.is_paused = true;
  await emit('recording-paused');
  await pass(1000);
  drawn = 0;
  expect(await questions(60_000)).toBe(120);
  expect([drawn, state.isPaused, state.activeDuration]).toEqual([0, true, 7]);
});

test('a page that is loaded anew during a recording, while nobody sees it, is right when it is seen', async () => {
  record();
  page.visibilityState = 'hidden';
  await open();
  expect(await questions(60_000)).toBe(6);
  await pass(3000);
  await become('visible');
  expect([state.isRecording, state.activeDuration]).toEqual([true, 63]);
  expect(await questions(1000)).toBe(2);
});

test('a recording that begins and ends while the page is hidden is known at once', async () => {
  await open();
  await become('hidden');
  record();
  await emit('recording-started');
  expect([state.isRecording, state.status]).toEqual([true, RecordingStatus.RECORDING]);
  rust.is_paused = true;
  await emit('recording-paused');
  expect(state.isPaused).toBe(true);
  stop();
  await emit('recording-stopped');
  expect([state.isRecording, state.activeDuration, state.status]).toEqual([false, null, RecordingStatus.STOPPING]);
  expect(await questions(60_000)).toBe(0);
  await become('visible');
  expect([state.isRecording, state.status]).toEqual([false, RecordingStatus.STOPPING]);
  expect(await questions(60_000)).toBe(0);
});

test('what no event has told is known when the page is seen', async () => {
  await open();
  await become('hidden');
  record();
  await pass(20_000);
  await become('visible');
  expect([state.isRecording, state.activeDuration]).toEqual([true, 20]);
  await become('hidden');
  stop();
  await become('visible');
  expect([state.isRecording, state.activeDuration]).toEqual([false, null]);
  // There is nothing to ask for any more
  expect(await questions(60_000)).toBe(0);
});
