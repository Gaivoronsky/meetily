import { RecordingStatus } from '@/contexts/RecordingStateContext';
import { RISE_SECONDS } from '@/lib/meetingLight';
import { type SpeakerJobStatus, whatHappens } from '@/lib/speakerQueue';

// How far the work on a new meeting is: what is told about it, and when it is over. contexts/MeetingStageContext knows the
// facts and has the clock. Nothing here changes the work itself.

export type Part = 'write' | 'voices' | 'summary';

/** What the page of an open meeting says about itself. Null while no meeting is open */
export interface PageWork {
  meetingId: string;
  isFromRecording: boolean;
  /** Loading, or it is not decided yet whether a summary is written */
  isPreparing: boolean;
  isSummarizing: boolean;
  /** The user has asked for the first summary and waits for it, from the click until it is written */
  isAsked?: boolean;
  /** The last summary could not be written, and the page says why */
  hasFailed?: boolean;
  /** The meeting could not be loaded, and the page shows only the error */
  isBroken?: boolean;
}

/** The part of it that only the content of the page knows */
export interface SummaryWork {
  /** The model and the text are looked at, before the summary has a status */
  isStarting: boolean;
  isSummarizing: boolean;
  isAsked: boolean;
  hasFailed: boolean;
}
export const NO_SUMMARY_WORK: SummaryWork = { isStarting: false, isSummarizing: false, isAsked: false, hasFailed: false };

export interface Told { part: Part; caption: string; progress: number }

export const HOME = '/';
const MEETING_PAGE = '/meeting-details';

/** The recording has stopped, and the page of its meeting is not open yet */
const FINISHING = [RecordingStatus.STOPPING, RecordingStatus.PROCESSING_TRANSCRIPTS, RecordingStatus.SAVING, RecordingStatus.COMPLETED];
export const isFinishing = (status: RecordingStatus) => FINISHING.includes(status);

/** Of a job that looks for the speakers, see retranscription.rs */
const LISTENING = ['decoding', 'vad', 'speakers'];
/** They are over in a moment, and nothing can be read so fast */
const LAST_STAGES = ['saving', 'complete'];

/** Fast at first, and never quite there: nobody knows how long it takes */
const byTime = (seconds: number) => 1 - Math.exp(-seconds / 25);

/** What is done with a meeting now, `seconds` after this part has begun. Null: nothing is left to do */
export function tell(status: RecordingStatus, job: SpeakerJobStatus | null, work: PageWork | null, seconds: number): Told | null {
  const writing: Told = { part: 'write', caption: 'Writing the text', progress: 0.25 * byTime(seconds) };
  // Nothing else is waited for, so the whole way is that of the summary
  if (work?.isAsked) return { part: 'summary', caption: 'Writing the summary', progress: 0.95 * byTime(seconds) };
  if (job) {
    const progress = 0.25 + 0.4 * (job.percent / 100);
    if (job.isRecognizing) return { part: 'voices', caption: 'Recognizing people', progress };
    // What leaves the computer has the same words everywhere
    if (job.company) return { part: 'write', caption: whatHappens(job), progress };
    if (job.running && !job.onlyText && LISTENING.includes(job.stage ?? '')) return { part: 'voices', caption: 'Telling the voices apart', progress };
    // While its recording is saved it only waits for that
    if (!job.running && isFinishing(status)) return writing;
    return job.isBehind ? { part: 'write', caption: 'Waiting for the meeting before', progress } : { ...writing, progress };
  }
  if (isFinishing(status)) return writing;
  if (work?.isSummarizing) return { part: 'summary', caption: 'Writing the summary', progress: 0.65 + 0.3 * byTime(seconds) };
  return work?.isPreparing ? writing : null;
}

/** The work on one meeting: since its recording has stopped, or since its open page has something to do */
export interface Followed extends Told {
  /** Null until the recording is saved */
  meetingId: string | null;
  isVeiled: boolean;
  /** It is about a summary that the user has asked for, and about nothing else as long as it is veiled */
  isAsked: boolean;
  /** Everything is done, and the light fills the window */
  isRising: boolean;
  /** From now on its page can open */
  isSaved: boolean;
  /** Its page was open */
  isOpen: boolean;
  /** The voices were compared with those of known people, so it can have names */
  wasCompared: boolean;
  /** A summary was written meanwhile */
  hasSummary: boolean;
  /** When this part has begun, on the clock of `Facts` */
  since: number;
}

export interface Facts {
  status: RecordingStatus;
  /** The recording has stopped just now, and the window can be seen */
  isStopSeen: boolean;
  path: string;
  /** The meeting that the last recording has become, as soon as that is known */
  savedId: string | null;
  job: SpeakerJobStatus | null;
  work: PageWork | null;
  /** Seconds. They only have to go on while something is veiled */
  now: number;
}

const BEGINNING: Followed = {
  part: 'write', caption: 'Writing the text', progress: 0, since: 0,
  meetingId: null, isVeiled: false, isAsked: false, isRising: false, isSaved: false, isOpen: false, wasCompared: false, hasSummary: false,
};

/** The recording that Home shows is not about the meeting that is open */
const tellOf = ({ status, job, work }: Facts, seconds: number) => tell(work ? RecordingStatus.IDLE : status, job, work, seconds);

/**
 * Whether the page is veiled if the user asks for a summary now. Not during a recording, and not while a company gets the
 * sound of this meeting: the page says that, and has the button that refuses it.
 */
export const canVeil = ({ status, path, job }: Facts) => (
  path === MEETING_PAGE && (status === RecordingStatus.IDLE || status === RecordingStatus.ERROR || isFinishing(status)) && !job?.company
);

/** What is waited for. Work on the text goes on without the veil if the user waits for a summary */
const awaited = ({ isAsked, isVeiled }: Followed, facts: Facts): Facts => (
  isAsked && isVeiled && facts.work ? { ...facts, job: null, work: { ...facts.work, isPreparing: false } } : facts
);

/** Whether this is still about the same meeting. If not, the veil goes at once: something else has to be seen */
function goesOn(last: Followed, facts: Facts): boolean {
  const { status, path, work } = facts;
  const isIdle = status === RecordingStatus.IDLE;
  // Idle without a saved meeting: the recording was discarded, or nothing of it could be saved
  if (path === HOME) return !last.isOpen && (isFinishing(status) || (isIdle && last.isSaved));
  if (path !== MEETING_PAGE) return false;
  // Another recording begins, or could not begin
  if (last.isVeiled && !(last.isAsked ? canVeil(facts) : isIdle || isFinishing(status))) return false;
  if (!work) return true;
  // Also while a job goes on: that can take minutes
  if (last.isVeiled && (work.isBroken || (last.isAsked && work.hasFailed))) return false;
  return work.meetingId === last.meetingId || (!last.isOpen && work.isFromRecording);
}

function begin(facts: Facts): Followed | null {
  const { status, isStopSeen, path, job, work, now } = facts;
  if (path === HOME && isFinishing(status)) return { ...BEGINNING, isVeiled: isStopSeen, since: now };
  if (path !== MEETING_PAGE || !work) return null;
  if (work.isAsked) return { ...BEGINNING, isAsked: true, isVeiled: canVeil(facts), since: now };
  // That a page loads is no work
  return job || work.isSummarizing ? { ...BEGINNING, since: now } : null;
}

/** What is told next. Between two kinds of work the last words stay, and nothing that was done is taken back */
function toldNow(last: Followed, facts: Facts): Pick<Followed, 'part' | 'caption' | 'progress' | 'since'> {
  const { job, work, now } = facts;
  const { part, caption, progress } = last;
  const next = tellOf(facts, 0);
  const isBetween = job ? LAST_STAGES.includes(job.stage ?? '') : work !== null && !work.isSummarizing && !work.isAsked;
  if (!next || isBetween) return { part, caption, progress, since: last.since };
  const since = next.part === part ? last.since : now;
  const told = tellOf(facts, now - since) ?? next;
  return { ...told, progress: Math.max(progress, told.progress), since };
}

/** The next state. The same object if nothing has changed, so it can be asked while React renders */
export function follow(last: Followed | null, facts: Facts): Followed | null {
  // Whatever has gone on until then: what was told about it is over
  const isAskedNow = !!facts.work?.isAsked && !last?.isAsked;
  const before = last && !isAskedNow && goesOn(last, facts) ? last : begin(facts);
  // The last words stay while the light rises
  if (!before || before.isRising) return before;
  const its = awaited(before, facts);
  const { status, savedId, job, work } = its;
  const next: Followed = {
    ...before,
    ...toldNow(before, its),
    isAsked: !!work?.isAsked || (before.isAsked && before.isVeiled),
    meetingId: work?.meetingId ?? savedId ?? before.meetingId,
    isSaved: before.isSaved || status === RecordingStatus.COMPLETED || work !== null,
    isOpen: before.isOpen || work !== null,
    wasCompared: before.wasCompared || !!job?.isRecognizing,
    hasSummary: work ? work.isSummarizing || (before.hasSummary && !work.hasFailed) : before.hasSummary,
  };
  const isSame = last !== null && (Object.keys(next) as Array<keyof Followed>).every((key) => Object.is(next[key], last[key]));
  return isSame ? last : next;
}

/** What is waited for, and for how many milliseconds */
export const WAITS = {
  /** The page of a meeting that is saved */
  page: 8000,
  /** An answer of that page. Something is wrong then, and the page can tell more about it than the light */
  answer: 20_000,
  /** Something else to do. Two kinds of work do not always touch */
  end: 400,
  rise: RISE_SECONDS * 1000,
};

/** Null: something is done, and it ends by itself */
export function waitsFor(followed: Followed, facts: Facts): keyof typeof WAITS | null {
  const its = awaited(followed, facts);
  const { status, job, work } = its;
  if (followed.isRising) return 'rise';
  if (!work) return status === RecordingStatus.IDLE ? 'page' : null;
  if (!tellOf(its, 0)) return 'end';
  return job || work.isSummarizing || work.isAsked ? null : 'answer';
}
