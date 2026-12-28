import React from 'react';
import { Loader2, Users } from 'lucide-react';
import { useSpeakerJob, useSpeakerQueue } from '@/contexts/SpeakerQueueContext';

/** Shown while a new recording waits for its speakers. */
export function SpeakerProgress({ meetingId }: { meetingId?: string }) {
  const queue = useSpeakerQueue();
  const job = useSpeakerJob(meetingId);
  if (!meetingId || !job) return null;

  return (
    <div
      role="status"
      className="flex items-center gap-2 px-4 py-2 text-xs border-b border-gray-200 bg-blue-50 text-blue-800"
    >
      {job.running
        ? <Loader2 className="h-4 w-4 shrink-0 animate-spin" />
        : <Users className="h-4 w-4 shrink-0" />}
      <span className="flex-1 tabular-nums">
        {job.running ? `Identifying speakers... ${job.percent}%` : 'Waiting to identify speakers'}
      </span>
      <button
        type="button"
        className="font-medium hover:underline"
        title="Keep the current transcript"
        onClick={() => queue?.skip(meetingId)}
      >
        Skip
      </button>
    </div>
  );
}
