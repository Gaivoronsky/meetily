import React, { useState } from 'react';
import { useRouter } from 'next/navigation';
import { invoke } from '@tauri-apps/api/core';
import { Loader2, Pause, Play, Square } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { RecordingStatus, useRecordingState } from '@/contexts/RecordingStateContext';
import { formatDuration } from '@/lib/time';
import { cn } from '@/lib/utils';

const BUSY: Partial<Record<RecordingStatus, string>> = {
  [RecordingStatus.STARTING]: 'Starting...',
  [RecordingStatus.STOPPING]: 'Stopping...',
  [RecordingStatus.PROCESSING_TRANSCRIPTS]: 'Finalizing transcription...',
  [RecordingStatus.SAVING]: 'Saving...',
};

/** Shows on every page that a recording goes on, and controls it. */
export function RecordingIndicator() {
  const router = useRouter();
  const { isRecording, isPaused, activeDuration, status } = useRecordingState();
  const [isChanging, setIsChanging] = useState(false);
  const busy = BUSY[status];

  if (!isRecording && !busy) return null;

  const change = async (command: string) => {
    setIsChanging(true);
    try {
      await invoke(command);
    } catch (error) {
      toast.error('Could not change the recording', { description: String(error) });
    } finally {
      setIsChanging(false);
    }
  };

  if (busy) {
    return (
      <div role="status" className="flex items-center gap-2 rounded-xl border border-line bg-card px-3 py-2.5 text-xs text-ink">
        <Loader2 className="size-3.5 shrink-0 animate-spin" /> {busy}
      </div>
    );
  }
  return (
    <div className="flex items-center gap-1 rounded-xl border border-line bg-card py-1.5 pl-3 pr-1.5">
      <button
        type="button"
        onClick={() => router.push('/')}
        title="Show the recording"
        className="flex min-w-0 flex-1 items-center gap-2 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <span
          aria-hidden="true"
          className={cn('size-2 shrink-0 rounded-full', isPaused ? 'bg-warn-ink' : 'animate-pulse bg-[#ff453a]')}
        />
        <span>
          <span className="block text-sm tabular-nums leading-4 text-ink">{formatDuration(activeDuration ?? 0)}</span>
          <span className="block text-2xs text-ink">{isPaused ? 'Paused' : 'Recording'}</span>
        </span>
      </button>
      <Button
        variant="ghost" size="icon" disabled={isChanging}
        title={isPaused ? 'Resume recording' : 'Pause recording'}
        onClick={() => change(isPaused ? 'resume_recording' : 'pause_recording')}
      >
        {isPaused ? <Play fill="currentColor" /> : <Pause fill="currentColor" />}
      </Button>
      <Button
        variant="ghost" size="icon" disabled={isChanging} title="Stop recording" className="text-danger-ink"
        onClick={() => change('stop_recording_from_any_page')}
      >
        <Square fill="currentColor" />
      </Button>
    </div>
  );
}
