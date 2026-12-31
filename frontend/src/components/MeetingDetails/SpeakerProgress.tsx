import React from 'react';
import { CloudUpload, FileText, Loader2, Users } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { useSpeakerJob, useSpeakerQueue } from '@/contexts/SpeakerQueueContext';
import type { SpeakerJobStatus } from '@/lib/speakerQueue';

function whatHappens({ running, company, isSent, isRecognizing, onlyText }: SpeakerJobStatus): string {
  if (isRecognizing) return 'Recognizing people...';
  if (company && isSent) return `${company} writes the transcript...`;
  if (company) return running ? `Preparing the sound for ${company}...` : `The sound of this meeting will be sent to ${company}`;
  if (onlyText) return running ? 'Writing the text once more from the whole recording...' : 'The text will be written once more from the whole recording';
  return running ? 'Identifying speakers...' : 'Waiting to identify speakers';
}

/** Shown while a new recording waits for its speakers, or for its text. */
export function SpeakerProgress({ meetingId }: { meetingId: string }) {
  const queue = useSpeakerQueue();
  const job = useSpeakerJob(meetingId);
  if (!job) return null;
  const Icon = job.company ? CloudUpload : job.onlyText ? FileText : Users;
  const kept = job.company ? 'the text of the recording' : 'the current transcript';
  // The new one is complete while people are recognized
  const whatStays = job.isRecognizing ? `Drop the new transcript and keep ${kept}` : `Keep ${kept}`;

  return (
    <div className="flex shrink-0 items-center gap-2 px-[var(--transcript-side,20px)] pb-2 text-xs text-ink-muted">
      {job.running ? <Loader2 className="size-3.5 shrink-0 animate-spin" /> : <Icon className="size-3.5 shrink-0" />}
      <span className="flex-1 tabular-nums">
        <span role="status">{whatHappens(job)}</span>
        {job.running && <span aria-hidden="true"> {job.percent}%</span>}
      </span>
      {job.company ? (
        <Button variant="ghost" size="sm" title={whatStays} onClick={() => queue?.refuseCompany(meetingId)}>
          {job.isSent ? 'Cancel' : 'Do not send'}
        </Button>
      ) : (
        <Button variant="ghost" size="sm" title={whatStays} onClick={() => queue?.skip(meetingId)}>
          Skip
        </Button>
      )}
    </div>
  );
}
