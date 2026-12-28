import { beforeEach, describe, expect, test } from 'bun:test';
import { type SpeakerJob, speakerJobFor, SpeakerQueue } from '../../src/lib/speakerQueue';

const job = (meetingId: string): SpeakerJob => ({
  meetingId, title: `Meeting ${meetingId}`, folderPath: `/${meetingId}`,
  provider: 'tinyasr', model: 'en-ru-uk', language: null,
});
const settle = () => new Promise((resolve) => setTimeout(resolve, 15));

let started: string[];
let cancels: number;
let busy: boolean;
let startError: string | null;
let finished: Array<[string, string | null]>;
let queue: SpeakerQueue;
beforeEach(() => {
  started = []; cancels = 0; busy = false; startError = null; finished = [];
  queue = new SpeakerQueue({
    start: async ({ meetingId }) => {
      if (startError) throw startError;
      started.push(meetingId);
    },
    cancel: async () => { cancels += 1; },
    isBusy: async () => busy,
  }, ({ meetingId }, error) => { finished.push([meetingId, error]); }, 1);
});

describe('speaker queue', () => {
  test('waits for the end of the recording, then reports progress and the result', async () => {
    queue.add(job('a'));
    await settle();
    expect(started).toEqual([]);
    expect(queue.status('a')).toEqual({ running: false, percent: 0 });

    queue.setPaused(false);
    await settle();
    queue.handleProgress('other', 90);
    queue.handleProgress('a', 40);
    expect(queue.status('a')).toEqual({ running: true, percent: 40 });

    queue.handleFinished('a', null);
    expect(queue.status('a')).toBeNull();
    expect(finished).toEqual([['a', null]]);
  });

  test('makes way for a new recording and starts again afterwards', async () => {
    queue.setPaused(false);
    queue.add(job('a'));
    await settle();
    queue.setPaused(true);
    await settle();
    expect(cancels).toBeGreaterThan(1); // repeated until the job really stops
    queue.handleFinished('a', 'Retranscription cancelled');
    await settle();
    const cancelsWhenStopped = cancels;
    expect(started).toEqual(['a']);
    expect(finished).toEqual([]);

    queue.add(job('b')); // the new recording
    queue.setPaused(false);
    await settle();
    expect(started).toEqual(['a', 'b']);
    queue.handleFinished('b', null);
    await settle();
    expect(started).toEqual(['a', 'b', 'a']);
    expect(cancels).toBe(cancelsWhenStopped);
    queue.handleFinished('a', null);
    expect(finished).toEqual([['b', null], ['a', null]]);
  });

  test('a recording that fails to start does not cancel the restarted job', async () => {
    queue.setPaused(false);
    queue.add(job('a'));
    await settle();
    queue.setPaused(true);
    queue.setPaused(false);
    queue.handleFinished('a', 'Retranscription cancelled');
    await settle();
    expect(started).toEqual(['a', 'a']);
    const cancelsBefore = cancels;
    await settle();
    expect(cancels).toBe(cancelsBefore);
  });

  test('a failure is reported and does not block the next meeting', async () => {
    queue.add(job('a'));
    queue.add(job('b'));
    queue.setPaused(false);
    await settle();
    queue.handleFinished('b', 'No audio file found');
    await settle();
    expect(finished).toEqual([['b', 'No audio file found']]);
    expect(started).toEqual(['b', 'a']);
  });

  test('a job that cannot be started is reported', async () => {
    startError = 'Audio is unavailable';
    queue.add(job('a'));
    queue.setPaused(false);
    await settle();
    expect(finished).toEqual([['a', 'Audio is unavailable']]);
    expect(queue.status('a')).toBeNull();
  });

  test('waits while the user transcribes something else', async () => {
    busy = true;
    queue.add(job('a'));
    queue.setPaused(false);
    await settle();
    expect(started).toEqual([]);
    busy = false;
    startError = 'Retranscription already in progress';
    await settle();
    expect(finished).toEqual([]);
    startError = null;
    await settle();
    expect(started).toEqual(['a']);
  });

  test('keeps the result of a transcription that the user started for a waiting meeting', async () => {
    busy = true;
    queue.setPaused(false);
    queue.add(job('a'));
    queue.handleFinished('a', 'Retranscription cancelled');
    expect(queue.status('a')).not.toBeNull();
    queue.handleFinished('a', null);
    busy = false;
    await settle();
    expect(started).toEqual([]);
    expect(finished).toEqual([]);
  });

  test('skipping stops the job without an error message', async () => {
    queue.setPaused(false);
    queue.add(job('a'));
    await settle();
    queue.add(job('b'));
    queue.skip('b');
    queue.skip('a');
    await settle();
    expect(cancels).toBeGreaterThan(0);
    queue.handleFinished('a', 'Retranscription cancelled');
    await settle();
    expect(started).toEqual(['a']);
    expect(finished).toEqual([]);
    expect(queue.status('a')).toBeNull();
  });

  test('the postponed summary is due once, also after skipping', () => {
    queue.add(job('a'));
    queue.skip('a');
    expect(queue.takeSummaryDue('a')).toBe(true);
    expect(queue.takeSummaryDue('a')).toBe(false);
  });
});

describe('job settings', () => {
  const meeting = { meetingId: 'a', title: 'A', folderPath: '/a' };

  test('use the engine and language of the recording', () => {
    expect(speakerJobFor(meeting, { provider: 'tinyasr', model: 'en-ru-uk' }, 'ru,en'))
      .toEqual({ ...meeting, provider: 'tinyasr', model: 'en-ru-uk', language: 'ru,en' });
    expect(speakerJobFor(meeting, { provider: 'localWhisper', model: 'base' }, 'ru'))
      .toMatchObject({ provider: 'whisper', language: 'ru' });
    expect(speakerJobFor(meeting, { provider: 'localWhisper', model: 'base' }, 'ru,en')?.language).toBeNull();
    expect(speakerJobFor(meeting, { provider: 'parakeet', model: 'v3' }, 'ru')?.language).toBeNull();
    expect(speakerJobFor(meeting, { provider: 'tinyasr', model: 'en-ru-uk' }, 'auto')?.language).toBeNull();
  });

  test('are missing for engines that cannot transcribe a file', () => {
    expect(speakerJobFor(meeting, { provider: 'openai', model: 'whisper-1' }, 'auto')).toBeNull();
    expect(speakerJobFor(meeting, { provider: 'tinyasr', model: '' }, 'auto')).toBeNull();
  });
});
