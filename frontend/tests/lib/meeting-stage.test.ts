import { describe, expect, test } from 'bun:test';
import { RecordingStatus } from '../../src/contexts/RecordingStateContext';
import { canVeil, type Facts, follow, type Followed, type PageWork, tell, waitsFor } from '../../src/lib/meetingStage';
import { type SpeakerJobStatus, whatHappens } from '../../src/lib/speakerQueue';

const { IDLE, STARTING, RECORDING, STOPPING, PROCESSING_TRANSCRIPTS, SAVING, COMPLETED, ERROR } = RecordingStatus;
const job = (more: Partial<SpeakerJobStatus> = {}): SpeakerJobStatus => ({ running: true, percent: 50, ...more });
const page = (more: Partial<PageWork> = {}): PageWork => ({ meetingId: 'm', isFromRecording: true, isPreparing: false, isSummarizing: false, ...more });
const say = (...[status, its, work]: [RecordingStatus, SpeakerJobStatus | null, PageWork | null]) => {
  const told = tell(status, its, work, 0);
  return told && [told.part, told.caption];
};

describe('what is told about a meeting', () => {
  test.each([STOPPING, PROCESSING_TRANSCRIPTS, SAVING, COMPLETED])('its text is written while the recording is %s', (status) => {
    expect(say(status, null, null)).toEqual(['write', 'Writing the text']);
    // It begins when everything is saved, so nothing is before it
    expect(say(status, job({ running: false }), null)).toEqual(['write', 'Writing the text']);
  });

  test.each(['decoding', 'vad', 'speakers'])('the voices are told apart: %s', (stage) => {
    expect(say(IDLE, job({ stage }), page({ isPreparing: true }))).toEqual(['voices', 'Telling the voices apart']);
    // Nobody looks for them then
    expect(say(IDLE, job({ stage, onlyText: true }), page({ isPreparing: true }))).toEqual(['write', 'Writing the text']);
  });

  test.each([undefined, 'transcribing', 'saving'])('a job writes the text: %s', (stage) => {
    expect(say(IDLE, job({ stage }), page())).toEqual(['write', 'Writing the text']);
  });

  test('people are recognized, also after a company has written the text', () => {
    const recognizing = { stage: 'recognizing', isRecognizing: true };
    expect(say(IDLE, job(recognizing), page())).toEqual(['voices', 'Recognizing people']);
    expect(say(IDLE, job({ ...recognizing, company: 'Deepgram', isSent: true }), page())).toEqual(['voices', 'Recognizing people']);
  });

  test('a job waits for the meeting before, but only if there is one', () => {
    expect(say(IDLE, job({ running: false, isBehind: true }), page())).toEqual(['write', 'Waiting for the meeting before']);
    expect(say(IDLE, job({ running: false }), page())).toEqual(['write', 'Writing the text']);
  });

  test('a company that gets the sound is named at every moment, with the words of the page', () => {
    const company = 'Deepgram';
    for (const its of [job({ company, running: false }), job({ company, stage: 'vad' }), job({ company, isSent: true, stage: 'transcribing' })]) {
      for (const status of [SAVING, COMPLETED, IDLE]) expect(say(status, its, null)).toEqual(['write', whatHappens(its)]);
    }
    expect(whatHappens(job({ company, running: false }))).toBe('The sound of this meeting will be sent to Deepgram');
  });

  test('the summary is written, but the text comes first', () => {
    expect(say(IDLE, null, page({ isSummarizing: true }))).toEqual(['summary', 'Writing the summary']);
    expect(say(IDLE, job({ stage: 'vad' }), page({ isSummarizing: true }))).toEqual(['voices', 'Telling the voices apart']);
  });

  test('whoever has asked for a summary is told only that, from the first moment on', () => {
    for (const its of [null, job({ stage: 'vad' }), job({ stage: 'recognizing', isRecognizing: true })]) {
      for (const more of [{ isPreparing: true }, { isPreparing: true, isSummarizing: true }, { isSummarizing: true }]) {
        expect(say(IDLE, its, page({ isAsked: true, ...more }))).toEqual(['summary', 'Writing the summary']);
      }
    }
  });

  test('a page that is not ready has something left, and a ready one has not', () => {
    expect(say(IDLE, null, page({ isPreparing: true }))).toEqual(['write', 'Writing the text']);
    expect(say(IDLE, null, page())).toBeNull();
    for (const status of [IDLE, STARTING, RECORDING, ERROR]) expect(say(status, null, null)).toBeNull();
  });
});

describe('how much is done', () => {
  const progress = (...args: Parameters<typeof tell>) => tell(...args)!.progress;

  test('each kind of work has its part of the way, and none of them begins below the one before', () => {
    const text = [0, 5, 60, 6000].map((seconds) => progress(SAVING, null, null, seconds));
    const speakers = [0, 30, 100].map((percent) => progress(IDLE, job({ percent, stage: 'speakers' }), page(), 7));
    const summary = [0, 25, 6000].map((seconds) => progress(IDLE, null, page({ isSummarizing: true }), seconds));
    expect(text[0]).toBe(0);
    expect(text.at(-1)).toBeCloseTo(0.25);
    expect(speakers).toEqual([0.25, expect.closeTo(0.37), 0.65]);
    expect(summary).toEqual([0.65, expect.closeTo(0.65 + 0.3 * (1 - 1 / Math.E)), expect.closeTo(0.95)]);
    const all = [...text, ...speakers, ...summary];
    expect(all).toEqual([...all].sort((a, b) => a - b));
  });

  test('a summary that was asked for has the whole way for itself', () => {
    const asked = [0, 25, 6000].map((seconds) => progress(IDLE, null, page({ isAsked: true }), seconds));
    expect(asked).toEqual([0, expect.closeTo(0.95 * (1 - 1 / Math.E)), expect.closeTo(0.95)]);
  });

  test('a job that waits has done nothing yet', () => {
    expect(progress(IDLE, job({ running: false, percent: 0 }), page(), 500)).toBe(0.25);
  });
});

describe('a summary that the user has asked for', () => {
  const facts = (work: Partial<PageWork> | null, more: Partial<Facts> = {}): Facts => ({
    status: IDLE, isStopSeen: false, path: '/meeting-details', savedId: 'm', job: null, now: 0, work: work && page({ isFromRecording: false, ...work }), ...more,
  });
  const ASKED = { isAsked: true, isPreparing: true };
  const veiled = follow(null, facts(ASKED))!;
  const look = (followed: Followed | null) => followed && [followed.isVeiled, followed.caption];

  test('veils the page at once, also if the text is still worked on, and begins anew then', () => {
    expect(look(veiled)).toEqual([true, 'Writing the summary']);
    const listening = job({ stage: 'speakers' });
    const before = follow(null, facts({}, { job: listening }))!;
    expect(look(before)).toEqual([false, 'Telling the voices apart']);
    const asked = follow(before, facts(ASKED, { job: listening, now: 9 }))!;
    expect([look(asked), asked.progress, asked.since]).toEqual([[true, 'Writing the summary'], 0, 9]);
  });

  test('is the only thing that is waited for', () => {
    const working = { job: job({ stage: 'recognizing', isRecognizing: true }) };
    const written = follow(veiled, facts({ isAsked: true, isSummarizing: true }, working))!;
    expect(written).toMatchObject({ caption: 'Writing the summary', wasCompared: false, hasSummary: true });
    expect(waitsFor(written, facts({ isAsked: true, isSummarizing: true }, working))).toBeNull();
    const done = facts({ isPreparing: true }, working);
    expect([look(follow(written, done)), waitsFor(written, done)]).toEqual([[true, 'Writing the summary'], 'end']);
  });

  test('has no time limit while its model is looked at, as the page of a new recording has', () => {
    expect(waitsFor(veiled, facts(ASKED))).toBeNull();
    expect(waitsFor(follow(null, facts({ isSummarizing: true }))!, facts({ isPreparing: true }))).toBe('answer');
  });

  test('is veiled once: not again after the text was shown, but after the next click', () => {
    const shown = { ...veiled, isVeiled: false };
    const goesOn = follow(shown, facts({ isAsked: true, isSummarizing: true }))!;
    expect(goesOn.isVeiled).toBe(false);
    // The page does not wait any more, and the user stops it there
    const stopped = follow(goesOn, facts({ isSummarizing: true }))!;
    expect(stopped.isAsked).toBe(false);
    expect(look(follow(stopped, facts(ASKED)))).toEqual([true, 'Writing the summary']);
  });

  test('takes the veil away at once if it fails, and if another recording begins', () => {
    expect(follow(veiled, facts({ hasFailed: true }))).toBeNull();
    for (const status of [STARTING, RECORDING]) {
      const next = facts({ isAsked: true, isSummarizing: true }, { status });
      const left = follow(veiled, next);
      expect(look(left)).toEqual([false, 'Writing the summary']);
      expect(follow(left, next)).toBe(left);
      // Not when that is over either
      expect(follow(left, facts({ isAsked: true, isSummarizing: true }))!.isVeiled).toBe(false);
    }
  });

  test('has no veil where something else has to be seen: a recording, or a company that gets the sound', () => {
    const can = (more: Partial<Facts>) => [canVeil(facts(null, more)), follow(null, facts(ASKED, more))!.isVeiled];
    for (const status of [STARTING, RECORDING]) expect(can({ status })).toEqual([false, false]);
    expect(can({ job: job({ company: 'Deepgram', running: false }) })).toEqual([false, false]);
    // A recording that could not begin was told on Home, and the meeting of the one before is being saved
    for (const status of [IDLE, ERROR, STOPPING, SAVING]) expect(can({ status })).toEqual([true, true]);
    expect(can({ job: job() })).toEqual([true, true]);
    expect(canVeil(facts(null, { path: '/' }))).toBe(false);
  });
});
