import React from 'react';
import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const modules = ['@tauri-apps/api/core', '../../src/contexts/RecordingStateContext'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
afterAll(() => { modules.forEach((name, index) => mock.module(name, () => originals[index])); });

const { RecordingStatus } = originals[1] as typeof import('../../src/contexts/RecordingStateContext');
let state: { status: string; statusMessage?: string };
const invoke = mock(async (_command: string, _args: unknown) => {});
mock.module('@tauri-apps/api/core', () => ({ ...originals[0], invoke }));
mock.module('../../src/contexts/RecordingStateContext', () => ({ ...originals[1], useRecordingState: () => state }));
const { RecordingPhaseReporter } = await import('../../src/components/RecordingPhaseReporter');

let view: ReactTestRenderer;
const become = async (status: string, statusMessage?: string) => {
  state = { status, statusMessage };
  await act(async () => { view.update(<RecordingPhaseReporter />); });
};
const reports = () => invoke.mock.calls.map(([command, args]) => {
  expect(command).toBe('set_recording_window_phase');
  return args;
});
beforeEach(async () => {
  invoke.mockClear();
  state = { status: RecordingStatus.IDLE };
  await act(async () => { view = create(<RecordingPhaseReporter />); });
});

test('the saving is reported once, whatever its steps are', async () => {
  await become(RecordingStatus.STARTING);
  await become(RecordingStatus.RECORDING);
  expect(invoke).not.toHaveBeenCalled();
  await become(RecordingStatus.STOPPING, 'Stopping recording...');
  await become(RecordingStatus.PROCESSING_TRANSCRIPTS, 'Processing 3 remaining chunks...');
  await become(RecordingStatus.PROCESSING_TRANSCRIPTS, 'Processing 2 remaining chunks...');
  await become(RecordingStatus.SAVING);
  await become(RecordingStatus.COMPLETED);
  await become(RecordingStatus.IDLE);
  expect(reports()).toEqual([{ phase: 'processing', message: null }, { phase: 'idle', message: null }]);
});

test('a discarded recording has nothing to report', async () => {
  await become(RecordingStatus.RECORDING);
  await become(RecordingStatus.IDLE);
  expect(invoke).not.toHaveBeenCalled();
});

test('a failed saving is reported, and a failed start is not: Rust knows it', async () => {
  await become(RecordingStatus.SAVING);
  await become(RecordingStatus.ERROR, 'The disk is full');
  await become(RecordingStatus.IDLE);
  await become(RecordingStatus.STARTING);
  await become(RecordingStatus.ERROR, 'No microphone');
  await become(RecordingStatus.IDLE);
  expect(reports()).toEqual([{ phase: 'processing', message: null }, { phase: 'failed', message: 'The disk is full' }]);
});
