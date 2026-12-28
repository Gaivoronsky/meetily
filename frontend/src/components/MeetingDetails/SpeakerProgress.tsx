import React from 'react';
import { Loader2, Users } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { useSpeakerJob, useSpeakerQueue } from '@/contexts/SpeakerQueueContext';

/** Shown while a new recording waits for its speakers. */
export function SpeakerProgress({ meetingId }: { meetingId: string }) {
  const queue = useSpeakerQueue();
  const job = useSpeakerJob(meetingId);
  if (!job) return null;

  return (
    <div className="flex shrink-0 items-center gap-2 pb-2 pl-5 pr-3 text-xs text-ink-muted">
      {job.running ? <Loader2 className="size-3.5 shrink-0 animate-spin" /> : <Users className="size-3.5 shrink-0" />}
      <span className="flex-1 tabular-nums">
        <span role="status">{job.running ? 'Identifying speakers...' : 'Waiting to identify speakers'}</span>
        {job.running && <span aria-hidden="true"> {job.percent}%</span>}
      </span>
      <Button variant="ghost" size="sm" title="Keep the current transcript" onClick={() => queue?.skip(meetingId)}>
        Skip
      </Button>
    </div>
  );
}
