import React from 'react';
import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const modules = ['@tauri-apps/api/core', '@tauri-apps/api/event', 'sonner'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
afterAll(() => { modules.forEach((name, index) => mock.module(name, () => originals[index])); });

let failure: string | null = null;
let send: (levels: Array<{ rms_level: number; peak_level: number }>) => void = () => {};
const invoke = mock(async (command: string, _args?: unknown) => {
  if (failure && command === 'start_audio_level_monitoring') throw failure;
});
const error = mock((_title: string, _options?: unknown) => {});
mock.module('@tauri-apps/api/core', () => ({ ...originals[0], invoke }));
mock.module('@tauri-apps/api/event', () => ({
  ...originals[1],
  listen: async (_name: string, handler: (event: { payload: unknown }) => void) => {
    send = (levels) => handler({ payload: { timestamp: 0, levels } });
    return () => { send = () => {}; };
  },
}));
mock.module('sonner', () => ({ ...originals[2], toast: { error } }));
const { MicrophoneTest } = await import('../../src/components/MicrophoneTest');

let view: ReactTestRenderer;
const calls = () => invoke.mock.calls.map(([command, args]) => [command.split('_')[0], (args as { deviceName: string | null } | undefined)?.deviceName]);
const shown = () => JSON.stringify(view.toJSON());
const click = () => act(async () => { view.root.findByType('button').props.onClick(); });
const level = (peak_level: number, times = 1) => act(async () => { for (let i = 0; i < times; i += 1) send([{ rms_level: peak_level / 2, peak_level }]); });
beforeEach(async () => {
  failure = null;
  invoke.mockClear();
  error.mockClear();
  await act(async () => { view = create(<MicrophoneTest device={null} />); });
});

test('the microphone is on only while the user tests it', async () => {
  expect(invoke).not.toHaveBeenCalled();
  await click();
  expect(calls()).toEqual([['start', null]]);
  await click();
  expect(calls()).toEqual([['start', null], ['stop', undefined]]);
  await click();
  await act(async () => { view.unmount(); });
  expect(calls().at(-1)).toEqual(['stop', undefined]);
});

test('it can answer a click on something else, and still ends', async () => {
  await act(async () => { view.update(<MicrophoneTest key="other" device={null} startsAtOnce />); });
  expect(calls()).toEqual([['start', null]]);
  await level(0.3, 2);
  // The newest moment is at the end
  const bars = () => view.root.findByProps({ role: 'meter' }).findAllByType('span').map(({ props }) => props.style.height);
  expect(bars().map((height) => height > 2).lastIndexOf(false)).toBe(bars().length - 3);
  await click();
  expect(calls().at(-1)![0]).toBe('stop');
});

test('the test tells whether a voice is heard', async () => {
  await click();
  expect(shown()).toContain('Opening the microphone');
  await level(0.001);
  expect(shown()).toContain('Say something.');
  await level(0.001, 60);
  expect(shown()).toContain('Nothing is heard.');
  await level(0.3);
  await level(0.001);
  expect(shown()).toContain('Meetily hears you.');
});

test('another microphone is tested after the last one was let go', async () => {
  await click();
  await level(0.3);
  await act(async () => { view.update(<MicrophoneTest device="Headset" />); });
  expect(calls()).toEqual([['start', null], ['stop', undefined], ['start', 'Headset']]);
  expect(shown()).not.toContain('Meetily hears you.');
});

test('the test ends with a recording, by itself or if there is no such microphone', async () => {
  await click();
  await act(async () => { view.update(<MicrophoneTest device={null} disabled />); });
  expect(calls().at(-1)![0]).toBe('stop');
  expect(shown()).toContain('Test microphone');

  await act(async () => { view.update(<MicrophoneTest device={null} />); });
  await click();
  await act(async () => { send([]); });
  expect(shown()).toContain('Test microphone');

  failure = 'Device not found';
  await click();
  expect(shown()).toContain('Test microphone');
  expect(error.mock.calls).toEqual([['Could not test the microphone', { description: 'Device not found' }]]);
});
