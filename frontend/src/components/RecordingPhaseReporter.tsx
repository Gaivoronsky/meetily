import { useEffect, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { RecordingStatus, useRecordingState } from '@/contexts/RecordingStateContext';

/** The recording window learns about a start and a recording by itself */
const PHASES: Partial<Record<RecordingStatus, 'processing' | 'idle' | 'failed'>> = {
  [RecordingStatus.STOPPING]: 'processing',
  [RecordingStatus.PROCESSING_TRANSCRIPTS]: 'processing',
  [RecordingStatus.SAVING]: 'processing',
  [RecordingStatus.COMPLETED]: 'idle',
  [RecordingStatus.IDLE]: 'idle',
  [RecordingStatus.ERROR]: 'failed',
};

/** Tells the recording window how the saving goes, which happens here and not in Rust. */
export function RecordingPhaseReporter() {
  const { status, statusMessage } = useRecordingState();
  const phase = PHASES[status];
  const message = phase === 'failed' ? statusMessage ?? null : null;
  const reported = useRef<typeof phase>('idle');

  useEffect(() => {
    // Only the end of a saving: after a reload a recording can still run, and Rust knows a failed start
    if (!phase || (phase !== 'processing' && reported.current !== 'processing')) return;
    reported.current = phase;
    invoke('set_recording_window_phase', { phase, message })
      .catch((error) => console.error('Failed to update the recording window:', error));
  }, [phase, message]);

  return null;
}
