import { afterAll, beforeEach, expect, jest, mock, test } from 'bun:test';
import type { Levels } from '../../src/lib/meetingLight';

const modules = ['@tauri-apps/api/core', '@tauri-apps/api/event'];
const originals = await Promise.all(modules.map(async (path) => ({ ...await import(path) })));
afterAll(() => modules.forEach((path, index) => mock.module(path, () => originals[index])));

/** What happens between the page and Rust, in its order */
let calls: string[] = [];
let heard: Set<(event: { payload: Levels }) => void> = new Set();
let answer: (on: boolean) => Promise<void> = async () => {};
const fakes = [
  {
    invoke: async (command: string, { on }: { on: boolean }) => {
      calls.push(`${command} ${on}`);
      await answer(on);
    },
  },
  {
    listen: async (event: string, listener: (event: { payload: Levels }) => void) => {
      calls.push(`listen ${event}`);
      heard.add(listener);
      return () => { heard.delete(listener); };
    },
  },
];
modules.forEach((path, index) => mock.module(path, () => ({ ...originals[index], ...fakes[index] })));
const { watchLevels } = await import('../../src/lib/recordingLevels');

const ON = ['listen recording-levels', 'watch_recording_levels true'];
const OFF = ['watch_recording_levels false'];
const ignore = () => {};
const settled = () => new Promise((resolve) => setTimeout(resolve));
const tell = (levels: Levels) => heard.forEach((listener) => listener({ payload: levels }));

beforeEach(() => {
  calls = [];
  answer = async () => {};
});

test('the first listener switches the levels on and the last one off', async () => {
  const got: Array<[string, Levels]> = [];
  const stopFirst = watchLevels((levels) => got.push(['first', levels]), ignore);
  const stopSecond = watchLevels((levels) => got.push(['second', levels]), ignore);
  await settled();
  expect(calls).toEqual(ON);

  const levels = { you: 0.5, others: 0 };
  tell(levels);
  expect(got).toEqual([['first', levels], ['second', levels]]);

  stopFirst();
  // React can clean up twice
  stopFirst();
  await settled();
  expect(calls).toEqual(ON);
  tell(levels);
  expect(got.length).toBe(3);

  stopSecond();
  tell(levels);
  expect(got.length).toBe(3);
  await settled();
  expect(calls).toEqual([...ON, ...OFF]);
  expect(heard.size).toBe(0);
});

test('the same function can listen twice', async () => {
  const listener = mock((_levels: Levels) => {});
  const stops = [watchLevels(listener, ignore), watchLevels(listener, ignore)];
  await settled();
  tell({ you: 0, others: 1 });
  expect(listener).toHaveBeenCalledTimes(2);
  stops[0]();
  await settled();
  expect(calls).toEqual(ON);
  stops[1]();
  await settled();
  expect(calls).toEqual([...ON, ...OFF]);
});

test('half a second without levels is silence, because they end without a last zero', async () => {
  const told: string[] = [];
  const stop = watchLevels(() => told.push('level'), () => told.push('silence'));
  await settled();
  jest.useFakeTimers();
  try {
    const loud = { you: 1, others: 0 };
    tell(loud);
    jest.advanceTimersByTime(499);
    tell(loud);
    jest.advanceTimersByTime(499);
    expect(told).toEqual(['level', 'level']);
    jest.advanceTimersByTime(1);
    expect(told).toEqual(['level', 'level', 'silence']);
    // Once, and until somebody is heard again
    jest.advanceTimersByTime(5000);
    tell(loud);
    expect(told).toEqual(['level', 'level', 'silence', 'level']);
    // Nobody listens any more
    stop();
    jest.advanceTimersByTime(5000);
    expect(told).toHaveLength(4);
  } finally {
    jest.useRealTimers();
  }
  await settled();
});

test('on and off reach Rust one after another', async () => {
  let finish = () => {};
  answer = (on) => (on ? new Promise((resolve) => { finish = resolve; }) : Promise.resolve());
  watchLevels(ignore, ignore)();
  const stop = watchLevels(ignore, ignore);
  await settled();
  expect(calls).toEqual(ON);
  finish();
  await settled();
  expect(calls).toEqual([...ON, ...OFF, ...ON]);
  expect(heard.size).toBe(1);
  finish();
  stop();
  await settled();
  expect(calls).toEqual([...ON, ...OFF, ...ON, ...OFF]);
  expect(heard.size).toBe(0);
});

test('a failure is told once and the next page tries again', async () => {
  const logged = mock((..._args: unknown[]) => {});
  const original = console.error;
  console.error = logged;
  try {
    answer = async () => { throw new Error('not now'); };
    watchLevels(ignore, ignore)();
    await settled();
    expect(calls).toEqual([...ON, ...OFF]);
    expect(logged).toHaveBeenCalledTimes(2);
    answer = async () => {};
    const stop = watchLevels(ignore, ignore);
    await settled();
    expect(calls).toEqual([...ON, ...OFF, ...ON]);
    expect(heard.size).toBe(1);
    stop();
    await settled();
    expect(heard.size).toBe(0);
    expect(logged).toHaveBeenCalledTimes(2);
  } finally {
    console.error = original;
  }
});
