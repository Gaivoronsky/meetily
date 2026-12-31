import React from 'react';
import { CloudUpload, FileText, Loader2, Users } from 'lucide-react';
import { Button, type ButtonProps } from '@/components/ui/button';
import { useSpeakerJob, useSpeakerQueue } from '@/contexts/SpeakerQueueContext';
import { type SpeakerJobStatus, whatHappens } from '@/lib/speakerQueue';

/** What the button beside a job does. The new transcript is complete while people are recognized */
const whatStays = ({ isRecognizing, company }: SpeakerJobStatus) => {
  const kept = company ? 'the text of the recording' : 'the current transcript';
  return isRecognizing ? `Drop the new transcript and keep ${kept}` : `Keep ${kept}`;
};

/** For a job with a company: it gets nothing, or nothing more. The veil over a new meeting has this button too. */
export function RefuseCompany({ meetingId, job, ...props }: { meetingId: string; job: SpeakerJobStatus } & ButtonProps) {
  const queue = useSpeakerQueue();
  return (
    <Button title={whatStays(job)} onClick={() => queue?.refuseCompany(meetingId)} {...props}>
      {job.isSent ? 'Cancel' : 'Do not send'}
    </Button>
  );
}

/** Shown while a new recording waits for its speakers, or for its text. */
export function SpeakerProgress({ meetingId }: { meetingId: string }) {
  const queue = useSpeakerQueue();
  const job = useSpeakerJob(meetingId);
  if (!job) return null;
  const Icon = job.company ? CloudUpload : job.onlyText ? FileText : Users;

  return (
    <div className="flex shrink-0 items-center gap-2 px-[var(--transcript-side,20px)] pb-2 text-xs text-ink-muted">
      {job.running ? <Loader2 className="size-3.5 shrink-0 animate-spin" /> : <Icon className="size-3.5 shrink-0" />}
      <span className="flex-1 tabular-nums">
        <span role="status">{whatHappens(job)}</span>
        {job.running && <span aria-hidden="true"> {job.percent}%</span>}
      </span>
      {job.company ? (
        <RefuseCompany meetingId={meetingId} job={job} variant="ghost" size="sm" />
      ) : (
        <Button variant="ghost" size="sm" title={whatStays(job)} onClick={() => queue?.skip(meetingId)}>
          Skip
        </Button>
      )}
    </div>
  );
}
