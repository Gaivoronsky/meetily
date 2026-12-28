import { languageForModel } from '@/lib/tinyasr';

// Identifies speakers in new recordings, one meeting at a time and never during a recording.

export interface SpeakerJob {
  meetingId: string;
  title: string;
  folderPath: string;
  provider: 'whisper' | 'parakeet' | 'tinyasr';
  model: string;
  /** null: automatic detection */
  language: string | null;
}

export interface SpeakerJobStatus {
  running: boolean;
  percent: number;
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
};

/** A job with the engine and language of live transcription, or null if the engine is not local. */
export function speakerJobFor(
  meeting: Pick<SpeakerJob, 'meetingId' | 'title' | 'folderPath'>,
  config: { provider: string; model: string },
  languagePreference: string
): SpeakerJob | null {
  const provider = ENGINES[config.provider];
  if (!provider || !config.model) return null;
  // The TinyASR engine reads the preference itself, exactly as during the recording.
  const language = provider === 'tinyasr'
    ? languagePreference
    : languageForModel(languagePreference, { provider });
  return { ...meeting, provider, model: config.model, language: language === 'auto' ? null : language };
}

export class SpeakerQueue {
  private jobs: SpeakerJob[] = [];
  private current: SpeakerJob | null = null;
  private attempt = 0;
  private percent = 0;
  /** The current job was stopped to make way for a recording and will run again. */
  private interrupted = false;
  private skipped = false;
  private paused = true;
  private running = false;
  private statuses = new Map<string, SpeakerJobStatus>();
  private listeners = new Set<() => void>();
  private summaryDue = new Set<string>();

  constructor(
    private readonly backend: SpeakerQueueBackend,
    private readonly onFinished: (job: SpeakerJob, error: string | null) => void,
    private readonly retryMs = 1000
  ) {}

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  };

  /** null when the meeting is not waiting for speakers */
  status(meetingId: string): SpeakerJobStatus | null {
    return this.statuses.get(meetingId) ?? null;
  }

  /** The newest recording goes first: its page is open. */
  add(job: SpeakerJob): void {
    this.jobs = [job, ...this.jobs.filter(({ meetingId }) => meetingId !== job.meetingId)];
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

  /** Paused while recording. The job in progress starts again afterwards. */
  setPaused(paused: boolean): void {
    if (paused === this.paused) return;
    this.paused = paused;
    if (!paused) {
      void this.run();
    } else if (this.current) {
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

  handleProgress(meetingId: string, percent: number): void {
    if (this.current?.meetingId !== meetingId) return;
    this.percent = percent;
    this.publish();
  }

  /** A transcription ended: started here or by the user. */
  handleFinished(meetingId: string, error: string | null): void {
    const job = this.jobs.find((candidate) => candidate.meetingId === meetingId);
    const wasCurrent = this.current?.meetingId === meetingId;
    const runAgain = error !== null && (!wasCurrent || (this.interrupted && !this.skipped));
    if (wasCurrent) this.current = null;
    if (job && !runAgain) {
      this.jobs = this.jobs.filter((candidate) => candidate !== job);
      if (wasCurrent && !(this.skipped && error !== null)) this.onFinished(job, error);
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
        this.current = job;
        this.attempt += 1;
        this.percent = 0;
        this.interrupted = false;
        this.skipped = false;
        this.publish();
        try {
          await this.backend.start(job);
        } catch (error) {
          const message = error instanceof Error ? error.message : String(error);
          if (message.includes('already in progress')) {
            this.current = null;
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

  private publish(): void {
    this.statuses = new Map(this.jobs.map((job) => {
      const running = job === this.current;
      return [job.meetingId, { running, percent: running ? this.percent : 0 }];
    }));
    this.listeners.forEach((listener) => listener());
  }
}
