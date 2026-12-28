import { beforeEach, expect, test } from 'bun:test';
import { forgetContinued, forgetWanted, recordingHasStarted, takeContinued, wantToContinue } from '../../src/lib/continueMeeting';

const stored = new Map<string, string>();
beforeEach(() => {
  stored.clear();
  (globalThis as any).sessionStorage = {
    getItem: (key: string) => stored.get(key) ?? null, setItem: (key: string, value: string) => stored.set(key, value), removeItem: (key: string) => stored.delete(key),
  };
});
const meeting = { id: 'a', title: 'Planning' };

test('a recording continues the meeting that was asked for, once', () => {
  wantToContinue(meeting, 1000);
  expect(recordingHasStarted(5000)).toEqual(meeting);
  expect(takeContinued()).toEqual(meeting);
  expect(takeContinued()).toBeNull();
});

test('a later recording does not continue it', () => {
  // The start was refused
  wantToContinue(meeting, 1000);
  expect(recordingHasStarted(1_200_000)).toBeNull();
  wantToContinue(meeting, 1000);
  forgetWanted();
  expect(recordingHasStarted(2000)).toBeNull();
  wantToContinue(meeting, 1000);
  recordingHasStarted(2000);
  // Its end was never seen, and another one starts
  expect(recordingHasStarted(3000)).toBeNull();
  expect(takeContinued()).toBeNull();
  wantToContinue(meeting, 1000);
  recordingHasStarted(2000);
  // A second start was refused, because this one runs
  forgetWanted();
  expect(sessionStorage.getItem('continue_meeting')).not.toBeNull();
  forgetContinued();
  expect(takeContinued()).toBeNull();
});
