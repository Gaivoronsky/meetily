import { voiceCompany } from '@/lib/dictation';
import { languageForModel } from '@/lib/tinyasr';

// What is done with new recordings: a company writes the text if the user has chosen one, and the speakers are identified.
// Without both, the model of this computer writes the text once more from the whole sound, in which it understands more than
// in the phrases of a running recording. All of it is one job, because each of them replaces the transcript. One meeting at
// a time, and never during a recording.

export interface SpeakerJob {
  meetingId: string;
  title: string;
  folderPath: string;
  provider: 'whisper' | 'parakeet' | 'tinyasr' | 'cohere';
  model: string;
  /** null: automatic detection */
  language: string | null;
  /** Gets the sound and writes the text. Without it a model on this computer does, to identify the speakers. */
  company?: {
    /** ID of the voice model */
    model: string;
    language: string | null;
    withSpeakers: boolean;
  };
  /** Only the text is written once more, and nobody is told apart. Nothing before `from` seconds changes: that is the first part of a meeting that was continued. */
  onlyText?: { from: number };
}

export interface SpeakerJobStatus {
  running: boolean;
  /** It does not run yet, because the job of another meeting does */
  isBehind?: boolean;
  percent: number;
  /** Who gets the sound */
  company?: string;
  /** It has got the first part of it */
  isSent?: boolean;
  /** The text is written, and the voices are compared with those of known people */
  isRecognizing?: boolean;
  onlyText?: boolean;
  /** What a running job does, as retranscription.rs names it. Not there before it has said so */
  stage?: string;
}

/** What the user reads about a job */
export function whatHappens({ running, company, isSent, isRecognizing, onlyText }: SpeakerJobStatus): string {
  if (isRecognizing) return 'Recognizing people...';
  if (company && isSent) return `${company} writes the transcript...`;
  if (company) return running ? `Preparing the sound for ${company}...` : `The sound of this meeting will be sent to ${company}`;
  if (onlyText) return running ? 'Writing the text once more from the whole recording...' : 'The text will be written once more from the whole recording';
  return running ? 'Identifying speakers...' : 'Waiting to identify speakers';
}

export interface SpeakerQueueBackend {
  start: (job: SpeakerJob) => Promise<void>;
  cancel: () => Promise<void>;
  /** Whether a transcription that the queue did not start is in progress */
  isBusy: () => Promise<boolean>;
}

const ENGINES: Record<string, SpeakerJob['provider'] | undefined> = {
  localWhisper: 'whisper',
  parakeet: 'parakeet',
  tinyasr: 'tinyasr',
  cohere: 'cohere',
};

/** A job with the engine and language of live transcription, or null if the engine is not local. */
export function speakerJobFor(
  meeting: Pick<SpeakerJob, 'meetingId' | 'title' | 'folderPath'>,
  config: { provider: string; model: string },
  languagePreference: string
): SpeakerJob | null {
  const provider = ENGINES[config.provider];
  if (!provider || !config.model) return null;
  // These engines read the preference themselves, exactly as during the recording.
  const language = provider === 'tinyasr' || provider === 'cohere'
    ? languagePreference
    : languageForModel(languagePreference, { provider });
  return { ...meeting, provider, model: config.model, language: language === 'auto' ? null : language };
}

/** It needs a second or two for a minute of sound on any Mac. The others take longer, and do not gain as much. */
const WRITES_TWICE = 'tinyasr';

/** The same job, but it identifies nobody. Null if the text of the recording is as good. */
export function onlyText(job: SpeakerJob, hasText: boolean, from = 0): SpeakerJob | null {
  return hasText && job.provider !== WRITES_TWICE ? null : { ...job, onlyText: { from } };
}

/** The same job, but a company writes the text. */
export function withCompany(job: SpeakerJob, model: string, languagePreference: string, withSpeakers: boolean): SpeakerJob {
  const language = languageForModel(languagePreference, { provider: 'company' });
  return { ...job, company: { model, language: language === 'auto' ? null : language, withSpeakers } };
}

export const companyOf = ({ company }: SpeakerJob) => (company ? voiceCompany({ voice_model: company.model }) : null);

/** What is left of a job if nothing may be sent */
function onlyHere({ company, ...job }: SpeakerJob): SpeakerJob | null {
  return !company || company.withSpeakers ? job : null;
}

/** A meeting can be continued before anything was done with its first part. That must not be forgotten for the text of the second one. */
function withFirstPart(job: SpeakerJob, waiting: SpeakerJob | undefined): SpeakerJob {
  if (!job.onlyText || !waiting) return job;
  return waiting.onlyText ? { ...job, onlyText: { from: Math.min(job.onlyText.from, waiting.onlyText.from) } } : waiting;
}

export class SpeakerQueue {
  private jobs: SpeakerJob[] = [];
  private current: SpeakerJob | null = null;
  private attempt = 0;
  private percent = 0;
  /** The current job was stopped to make way for a recording and will run again. */
  private interrupted = false;
  private skipped = false;
  /** The company of the current job is not wanted any more. */
  private refused = false;
  /** The company of the current job has got the first part of the sound. */
  private isSent = false;
  private stage: string | undefined;
  /** Since then the page of the newest meeting can show who gets the sound. */
  private shownSince = 0;
  private paused = true;
  private running = false;
  private statuses = new Map<string, SpeakerJobStatus>();
  private listeners = new Set<() => void>();
  private summaryDue = new Set<string>();
  /** The veil over this meeting tells that it is done, see MeetingStageContext. That something has failed is told as always. */
  private veiled: string | null = null;

  constructor(
    private readonly backend: SpeakerQueueBackend,
    private readonly onFinished: (job: SpeakerJob, error: string | null) => void,
    private readonly retryMs = 1000,
    /** So long the page of the meeting shows who gets the sound before that happens */
    private readonly noticeMs = 10_000
  ) {}

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  };

  /** null when the meeting is not waiting for speakers */
  status(meetingId: string): SpeakerJobStatus | null {
    return this.statuses.get(meetingId) ?? null;
  }

  /** Whether a job waits or runs. All of them are only in the memory of this page */
  isBusy = (): boolean => this.jobs.length > 0;

  /** The newest recording goes first: its page is open. */
  add(newest: SpeakerJob): void {
    const job = withFirstPart(newest, this.jobs.find(({ meetingId }) => meetingId === newest.meetingId));
    this.jobs = [job, ...this.jobs.filter(({ meetingId }) => meetingId !== job.meetingId)];
    this.shownSince = Date.now();
    this.summaryDue.add(job.meetingId);
    this.publish();
    void this.run();
  }

  /** Leave the transcript of a meeting as it is. */
  skip(meetingId: string): void {
    if (this.current?.meetingId === meetingId) {
      this.skipped = true;
      void this.stopCurrent();
      return;
    }
    this.jobs = this.jobs.filter((job) => job.meetingId !== meetingId);
    this.publish();
  }

  /** Send nothing of a meeting. Its speakers are still identified here, if that was wanted. */
  refuseCompany(meetingId: string): void {
    if (this.current?.meetingId === meetingId) {
      if (!this.current.company) return;
      this.refused = true;
      void this.stopCurrent();
      return;
    }
    this.replace(meetingId, onlyHere);
    this.publish();
  }

  /** The choice in the settings. Without one nothing more is sent. If it is another company, or if all of the text is there already, the one before ends what it has begun: that is paid. */
  setCompany(model: string | null): void {
    for (const job of [...this.jobs]) {
      const isPaid = job === this.current && this.isSent;
      if (job.company && job.company.model !== model && !(isPaid && (model || this.stage === 'recognizing'))) this.refuseCompany(job.meetingId);
    }
  }

  setVeiled(meetingId: string | null): void {
    this.veiled = meetingId;
  }

  /** Paused while recording. The job in progress starts again afterwards. */
  setPaused(paused: boolean): void {
    if (paused === this.paused) return;
    this.paused = paused;
    if (!paused) {
      this.shownSince = Date.now();
      void this.run();
    } else if (this.current && !this.isSent) {
      // What a company has got is paid, and waiting for its answer disturbs no recording
      this.interrupted = true;
      void this.stopCurrent();
    }
  }

  /**
   * Whether the automatic summary of a recording was put off until its speakers are known.
   * True once, so that the summary is not generated again on the next visit.
   */
  takeSummaryDue(meetingId: string): boolean {
    return this.summaryDue.delete(meetingId);
  }

  handleProgress(meetingId: string, percent: number, stage?: string): void {
    if (this.current?.meetingId !== meetingId) return;
    this.percent = percent;
    if (this.current.company && stage === 'transcribing') this.isSent = true;
    this.stage = stage;
    this.publish();
  }

  /** A transcription ended: started here or by the user. */
  handleFinished(meetingId: string, error: string | null): void {
    const job = this.jobs.find((candidate) => candidate.meetingId === meetingId);
    const wasCurrent = this.current?.meetingId === meetingId;
    const runAgain = error !== null && (!wasCurrent || (this.interrupted && !this.skipped && !this.refused));
    if (wasCurrent) this.current = null;
    if (job && !runAgain) {
      // The company has failed or was refused. The speakers do not need it.
      const rest = wasCurrent && error !== null && !this.skipped && job.company ? onlyHere : () => null;
      this.replace(meetingId, rest);
      const isKnown = error === null ? this.veiled === meetingId : this.skipped || this.refused;
      if (wasCurrent && !isKnown) this.onFinished(job, error);
    }
    this.publish();
    void this.run();
  }

  private async run(): Promise<void> {
    if (this.running) return;
    this.running = true;
    try {
      while (!this.paused && !this.current && this.jobs.length > 0) {
        if (await this.backend.isBusy().catch(() => false)) {
          await this.wait();
          continue;
        }
        const job = this.jobs[0];
        if (this.paused || !job) continue; // changed in the meantime
        if (job.company && Date.now() < this.shownSince + this.noticeMs) {
          await this.wait();
          continue;
        }
        this.current = job;
        this.attempt += 1;
        this.percent = 0;
        this.interrupted = false;
        this.skipped = false;
        this.refused = false;
        this.isSent = false;
        this.stage = undefined;
        this.publish();
        try {
          await this.backend.start(job);
        } catch (error) {
          const message = error instanceof Error ? error.message : String(error);
          if (message.includes('already in progress')) {
            this.current = null;
            // It waits again, but what the user has said in that moment counts
            if (this.skipped) this.replace(job.meetingId, () => null);
            else if (this.refused) this.replace(job.meetingId, onlyHere);
            this.publish();
            await this.wait();
          } else {
            this.interrupted = false;
            this.handleFinished(job.meetingId, message);
          }
        }
      }
    } finally {
      this.running = false;
    }
  }

  private async stopCurrent(): Promise<void> {
    const { attempt } = this;
    // Repeated, because a job that has not really started yet ignores the command.
    while (this.current && this.attempt === attempt) {
      await this.backend.cancel().catch(() => {});
      await this.wait();
    }
  }

  private wait(): Promise<void> {
    return new Promise((resolve) => setTimeout(resolve, this.retryMs));
  }

  private replace(meetingId: string, change: (job: SpeakerJob) => SpeakerJob | null): void {
    this.jobs = this.jobs.flatMap((job) => (job.meetingId === meetingId ? change(job) ?? [] : job));
  }

  private publish(): void {
    this.statuses = new Map(this.jobs.map((job) => {
      const running = job === this.current;
      const company = companyOf(job);
      return [job.meetingId, {
        running, percent: running ? this.percent : 0, ...(company && { company, isSent: running && this.isSent }),
        ...(running && this.stage && { stage: this.stage }), ...(running && this.stage === 'recognizing' && { isRecognizing: true }),
        ...(job.onlyText && { onlyText: true }), ...(!running && this.current && { isBehind: true }),
      }];
    }));
    this.listeners.forEach((listener) => listener());
  }
}
