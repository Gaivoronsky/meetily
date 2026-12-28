'use client';

import { useRecordingState } from '@/contexts/RecordingStateContext';
import { formatDuration } from '@/lib/time';
import { cn } from '@/lib/utils';

export function RecordingDot({ isPaused }: { isPaused: boolean }) {
  return (
    <span
      aria-hidden="true"
      className={cn('size-2 shrink-0 rounded-full', isPaused ? 'bg-warn-ink' : 'animate-pulse bg-[#ff453a]')}
    />
  );
}

/** Length of the recording and whether it is paused, for headers. */
export function RecordingStatusBar({ isPaused = false }: { isPaused?: boolean }) {
  const { activeDuration } = useRecordingState();

  return (
    <p className="mx-2 flex shrink-0 items-center gap-2 text-ctl tabular-nums text-ink-muted">
      <RecordingDot isPaused={isPaused} />
      {isPaused && 'Paused · '}{formatDuration(activeDuration ?? 0)}
    </p>
  );
}
