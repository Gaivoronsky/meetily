import { afterEach, beforeEach, describe, expect, mock, spyOn, test } from 'bun:test';
import { onlyText, type SpeakerJob, speakerJobFor, SpeakerQueue, withCompany } from '../../src/lib/speakerQueue';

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

  test('tells what the job does, and when known people are recognized', async () => {
    queue.setPaused(false);
    queue.add(job('a'));
    await settle();
    const seen = ['transcribing', 'recognizing', 'saving'].map((stage) => {
      queue.handleProgress('a', 80, stage);
      const { isRecognizing, stage: told } = queue.status('a')!;
      return [isRecognizing, told];
    });
    expect(seen).toEqual([[undefined, 'transcribing'], [true, 'recognizing'], [undefined, 'saving']]);

    // The next one begins with something else
    queue.handleProgress('a', 80, 'recognizing');
    queue.handleFinished('a', null);
    queue.add(job('b'));
    await settle();
    expect(queue.status('b')).toEqual({ running: true, percent: 0 });
  });

  test('does not tell that a meeting is done while a veil tells it, but that it has failed', async () => {
    queue.setPaused(false);
    const finish = async (meetingId: string, error: string | null) => {
      queue.add(job(meetingId));
      await settle();
      queue.handleFinished(meetingId, error);
    };
    queue.setVeiled('a');
    await finish('a', null);
    expect(queue.status('a')).toBeNull();
    expect(finished).toEqual([]);
    await finish('a', 'No audio file found');
    // Another meeting, and the same one without its veil
    await finish('b', null);
    queue.setVeiled(null);
    await finish('a', null);
    expect(finished).toEqual([['a', 'No audio file found'], ['b', null], ['a', null]]);
  });

  test('tells whether another meeting is worked on before this one', async () => {
    const both = () => [queue.status('a'), queue.status('b')];
    queue.add(job('a'));
    queue.add(job('b'));
    // They wait for the end of a recording
    expect(both()).toEqual([{ running: false, percent: 0 }, { running: false, percent: 0 }]);
    queue.setPaused(false);
    await settle();
    expect(both()).toEqual([{ running: false, percent: 0, isBehind: true }, { running: true, percent: 0 }]);
    queue.handleFinished('b', null);
    await settle();
    expect(both()).toEqual([{ running: true, percent: 0 }, null]);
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

  test('a meeting that is continued at once gets the text of its first part too', async () => {
    const jobs: SpeakerJob[] = [];
    const continued = async (first: SpeakerJob) => {
      const own = new SpeakerQueue({ start: async (job) => { jobs.push(job); }, cancel: async () => {}, isBusy: async () => false }, () => {}, 1, 0);
      own.add(first);
      own.add(onlyText(job('a'), true, 90)!);
      own.setPaused(false);
      await settle();
      return jobs.splice(0);
    };
    expect(await continued(onlyText(job('a'), false)!)).toEqual([{ ...job('a'), onlyText: { from: 0 } }]);
    expect(await continued(onlyText(job('a'), true, 40)!)).toEqual([{ ...job('a'), onlyText: { from: 40 } }]);
    // The speakers, or a company that the user has chosen, are for all of it
    const sent = withCompany(job('a'), 'deepgram/nova-3', 'auto', false);
    expect(await continued(job('a'))).toEqual([job('a')]);
    expect(await continued(sent)).toEqual([sent]);
    expect(await continued(job('b'))).toEqual([{ ...job('a'), onlyText: { from: 90 } }]);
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

describe('a company that writes the text', () => {
  const model = 'deepgram/nova-3';
  let sent: Array<string | null>;
  /** Something else begins in the moment of the start, after this */
  let beforeOther: (() => void) | null;
  // The page shows the company for as long as this clock says, however slow the computer is
  let time: number;
  beforeEach(() => {
    [sent, beforeOther, time] = [[], null, 1_000_000];
    spyOn(Date, 'now').mockImplementation(() => time);
    queue = new SpeakerQueue({
      start: async (started) => {
        if (beforeOther) {
          beforeOther();
          beforeOther = null;
          throw 'Retranscription already in progress';
        }
        sent.push(started.company ? started.company.model : null);
      },
      cancel: async () => { cancels += 1; },
      isBusy: async () => false,
    }, ({ meetingId }, error) => { finished.push([meetingId, error]); }, 1);
    queue.setCompany(model);
    queue.setPaused(false);
  });
  afterEach(() => { mock.restore(); });
  const company = (meetingId: string, withSpeakers: boolean) => withCompany(job(meetingId), model, 'ru', withSpeakers);
  const notice = () => {
    time += 10_000;
    return settle();
  };

  test('gets nothing before the page has shown who it is, and nothing after a refusal', async () => {
    queue.add(company('a', false));
    await settle();
    expect(sent).toEqual([]);
    expect(queue.status('a')).toEqual({ running: false, percent: 0, company: 'Deepgram', isSent: false });
    queue.refuseCompany('a');
    expect(queue.status('a')).toBeNull();
    // The speakers are identified here, and at once
    queue.add(company('b', true));
    queue.refuseCompany('b');
    await settle();
    expect(sent).toEqual([null]);
    await notice();
    expect(sent).toEqual([null]);
  });

  test('writes the text and the speakers in one go', async () => {
    queue.add(company('a', true));
    await notice();
    expect(sent).toEqual([model]);
    queue.handleProgress('a', 40, 'speakers');
    expect(queue.status('a')).toMatchObject({ running: true, isSent: false });
    queue.handleProgress('a', 45, 'transcribing');
    expect(queue.status('a')).toEqual({ running: true, percent: 45, company: 'Deepgram', isSent: true, stage: 'transcribing' });
    // Its text is there, and a recording does not stop what is left
    queue.handleProgress('a', 80, 'recognizing');
    expect(queue.status('a')).toEqual({ running: true, percent: 80, company: 'Deepgram', isSent: true, stage: 'recognizing', isRecognizing: true });
    queue.setPaused(true);
    await settle();
    expect(cancels).toBe(0);
    queue.setPaused(false);
    queue.handleFinished('a', null);
    await settle();
    expect(sent).toEqual([model]);
    expect(finished).toEqual([['a', null]]);
  });

  test('that fails is not asked again, and the speakers are identified here', async () => {
    queue.add(company('a', true));
    queue.add(company('b', false));
    await notice();
    queue.handleFinished('b', 'Deepgram was not reached.');
    expect(queue.status('b')).toBeNull();
    await notice();
    queue.handleFinished('a', 'Deepgram was not reached.');
    await settle();
    expect(sent).toEqual([model, model, null]);
    expect(finished).toEqual([['b', 'Deepgram was not reached.'], ['a', 'Deepgram was not reached.']]);
    queue.handleFinished('a', null);
    expect(queue.status('a')).toBeNull();
  });

  test('makes way for a recording only as long as it has got nothing', async () => {
    queue.add(company('a', true));
    await notice();
    queue.setPaused(true);
    await settle();
    expect(cancels).toBeGreaterThan(0);
    queue.handleFinished('a', 'Retranscription cancelled');
    queue.setPaused(false);
    await settle();
    // The page shows it again first
    expect(sent).toEqual([model]);
    await notice();
    expect(sent).toEqual([model, model]);

    queue.handleProgress('a', 50, 'transcribing');
    const cancelsBefore = cancels;
    queue.setPaused(true);
    await settle();
    expect(cancels).toBe(cancelsBefore);
    // Now it fails, and the model here waits for the end of the recording
    queue.handleFinished('a', 'Deepgram was not reached.');
    await settle();
    expect(sent).toEqual([model, model]);
    queue.setPaused(false);
    await settle();
    expect(sent).toEqual([model, model, null]);
  });

  test('can still be refused while it works, without an error message', async () => {
    queue.add(company('a', true));
    await notice();
    queue.handleProgress('a', 50, 'transcribing');
    queue.refuseCompany('a');
    await settle();
    expect(cancels).toBeGreaterThan(0);
    queue.handleFinished('a', 'Retranscription cancelled');
    await settle();
    expect(sent).toEqual([model, null]);
    expect(finished).toEqual([]);
  });

  test.each([
    ['refused', () => queue.refuseCompany('a'), [null]],
    ['deleted', () => queue.skip('a'), []],
  ])('gets nothing of a meeting that is %s while something else begins', async (_name, stop, expected) => {
    beforeOther = stop;
    queue.add(company('a', true));
    await notice();
    expect(sent).toEqual(expected);
  });

  test('has done its work when people are recognized, so the choice in the settings drops nothing', async () => {
    queue.add(company('a', true));
    await notice();
    queue.handleProgress('a', 50, 'transcribing');
    queue.handleProgress('a', 80, 'recognizing');
    queue.setCompany(null);
    await settle();
    expect(cancels).toBe(0);
    queue.handleFinished('a', null);
    await settle();
    expect(sent).toEqual([model]);
    expect(finished).toEqual([['a', null]]);

    // The user can still drop it
    queue.add(company('b', true));
    await notice();
    queue.handleProgress('b', 50, 'transcribing');
    queue.handleProgress('b', 80, 'recognizing');
    queue.refuseCompany('b');
    await settle();
    expect(cancels).toBeGreaterThan(0);
    queue.handleFinished('b', 'Retranscription cancelled');
  });

  test('gets nothing any more when the choice in the settings changes', async () => {
    queue.add(company('a', false));
    queue.add(company('b', true));
    queue.setCompany('groq/whisper-large-v3');
    expect(queue.status('a')).toBeNull();
    await notice();
    expect(sent).toEqual([null]);
  });

  test('ends what it has begun if another one is chosen, but not if nobody is', async () => {
    queue.add(company('a', false));
    await notice();
    queue.handleProgress('a', 50, 'transcribing');
    queue.setCompany('groq/whisper-large-v3');
    await settle();
    expect(cancels).toBe(0);
    queue.setCompany(null);
    await settle();
    expect(cancels).toBeGreaterThan(0);
    queue.handleFinished('a', 'Retranscription cancelled');
    expect(queue.status('a')).toBeNull();
    expect(finished).toEqual([]);
  });

  test('is asked in the language of the meetings, if it is one', () => {
    expect(withCompany(job('a'), model, 'ru', true).company).toEqual({ model, language: 'ru', withSpeakers: true });
    for (const preference of ['auto', 'ru,en', 'auto-translate']) {
      expect(withCompany(job('a'), model, preference, false).company!.language).toBeNull();
    }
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
    // Cohere tells that it does not know a language, instead of guessing
    expect(speakerJobFor(meeting, { provider: 'cohere', model: 'transcribe-2' }, 'ru'))
      .toMatchObject({ provider: 'cohere', model: 'transcribe-2', language: 'ru' });
  });

  test('write the text once more if that is quick, or if there is none', () => {
    const quick = job('a');
    const other: SpeakerJob = { ...quick, provider: 'whisper', model: 'small' };
    expect(onlyText(quick, true, 90)).toEqual({ ...quick, onlyText: { from: 90 } });
    expect(onlyText(other, true)).toBeNull();
    expect(onlyText(other, false)).toEqual({ ...other, onlyText: { from: 0 } });
  });

  test('are missing for engines that cannot transcribe a file', () => {
    expect(speakerJobFor(meeting, { provider: 'openai', model: 'whisper-1' }, 'auto')).toBeNull();
    expect(speakerJobFor(meeting, { provider: 'tinyasr', model: '' }, 'auto')).toBeNull();
  });
});
