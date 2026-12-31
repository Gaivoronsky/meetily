import { describe, expect, test } from 'bun:test';
import { RecordingStatus } from '../../src/contexts/RecordingStateContext';
import { type PageWork, tell } from '../../src/lib/meetingStage';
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

  test('a job that waits has done nothing yet', () => {
    expect(progress(IDLE, job({ running: false, percent: 0 }), page(), 500)).toBe(0.25);
  });
});
