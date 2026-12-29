import React from 'react';
import { afterAll, expect, mock, test } from 'bun:test';
import { act, create } from 'react-test-renderer';
import type { LiveSpeakerUpdate, LiveVoices } from '../../src/lib/speakers';

const modules = ['../../src/contexts/RecordingStateContext', '../../src/services/transcriptService', '../../src/services/recordingService', '../../src/services/indexedDBService'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
const originalStorage = Object.getOwnPropertyDescriptor(globalThis, 'sessionStorage');
afterAll(() => {
  modules.forEach((name, index) => mock.module(name, () => originals[index]));
  if (originalStorage) Object.defineProperty(globalThis, 'sessionStorage', originalStorage);
  else Reflect.deleteProperty(globalThis, 'sessionStorage');
});

let hear: (update: LiveSpeakerUpdate) => void;
const started = new Set<() => void>();
const stop = async () => () => {};
mock.module(modules[0], () => ({ ...originals[0], useRecordingState: () => ({ isRecording: false }) }));
mock.module(modules[1], () => ({ ...originals[1], transcriptService: {
  onTranscriptUpdate: stop, onLiveSpeaker: async (callback: typeof hear) => { hear = callback; return () => {}; },
} }));
mock.module(modules[2], () => ({ ...originals[2], recordingService: {
  onRecordingStarted: async (callback: () => void) => { started.add(callback); return () => { started.delete(callback); }; },
  onRecordingStopped: stop, onRecordingCancelled: stop, getRecordingMeetingName: async () => 'Weekly',
} }));
mock.module(modules[3], () => ({ ...originals[3], indexedDBService: { init: async () => {}, saveMeetingMetadata: async () => {}, getMeetingMetadata: async () => null } }));
Object.defineProperty(globalThis, 'sessionStorage', { configurable: true, value: { getItem: () => null, setItem() {}, removeItem() {} } });
const { TranscriptProvider, useTranscripts } = await import('../../src/contexts/TranscriptContext');

test('the voices of the others belong to one recording', async () => {
  let voices: LiveVoices = {};
  const Probe = () => {
    voices = useTranscripts().liveVoices;
    return null;
  };
  await act(async () => { create(<TranscriptProvider><Probe /></TranscriptProvider>); });
  await act(async () => {
    hear({ sequence_id: 4, voice: 1, joined: [] });
    hear({ sequence_id: 6, voice: 2, joined: [] });
  });
  expect(voices).toEqual({ 4: 1, 6: 2 });
  await act(async () => { hear({ sequence_id: 9, voice: 1, joined: [[2, 1]] }); });
  expect(voices).toEqual({ 4: 1, 6: 1, 9: 1 });
  await act(async () => { started.forEach((callback) => callback()); });
  expect(voices).toEqual({});
});
