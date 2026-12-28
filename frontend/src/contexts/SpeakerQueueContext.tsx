'use client';

import React, { createContext, useCallback, useContext, useEffect, useState, useSyncExternalStore } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { toast } from 'sonner';
import { RecordingStatus, useRecordingState } from '@/contexts/RecordingStateContext';
import { type SpeakerJob, type SpeakerJobStatus, SpeakerQueue } from '@/lib/speakerQueue';

export const SpeakerQueueContext = createContext<SpeakerQueue | null>(null);

const RECORDING_STATUSES = [
  RecordingStatus.STARTING,
  RecordingStatus.RECORDING,
  RecordingStatus.STOPPING,
  RecordingStatus.PROCESSING_TRANSCRIPTS,
  RecordingStatus.SAVING,
];

const backend = {
  start: async ({ meetingId, folderPath, language, model, provider }: SpeakerJob) => {
    await invoke('start_retranscription_command', {
      meetingId,
      meetingFolderPath: folderPath,
      language,
      model,
      provider,
      identifySpeakers: true,
      speakerCount: null,
    });
  },
  cancel: () => invoke<void>('cancel_retranscription_command'),
  isBusy: async () => (
    await invoke<boolean>('is_retranscription_in_progress_command')
    || await invoke<boolean>('is_import_in_progress_command')
  ),
};

function notifyFinished({ title }: SpeakerJob, error: string | null) {
  if (error === null) {
    toast.success('Speakers identified', { description: title });
  } else {
    toast.error('Could not identify speakers', {
      description: `${title}: ${error}. The transcript was not changed.`,
    });
  }
}

/** Identifies speakers in new recordings in the background, on whichever page the user is. */
export function SpeakerQueueProvider({ children }: { children: React.ReactNode }) {
  const { isRecording, status } = useRecordingState();
  const [queue] = useState(() => new SpeakerQueue(backend, notifyFinished));
  const [listening, setListening] = useState(false);

  useEffect(() => {
    const subscriptions = Promise.all([
      listen<{ meeting_id: string; progress_percentage: number }>('retranscription-progress', ({ payload }) => {
        queue.handleProgress(payload.meeting_id, payload.progress_percentage);
      }),
      listen<{ meeting_id: string }>('retranscription-complete', ({ payload }) => {
        queue.handleFinished(payload.meeting_id, null);
      }),
      listen<{ meeting_id: string; error: string }>('retranscription-error', ({ payload }) => {
        queue.handleFinished(payload.meeting_id, payload.error);
      }),
    ]);
    let current = true;
    subscriptions
      .then(() => { if (current) setListening(true); })
      .catch((error) => console.error('Failed to follow speaker identification:', error));
    return () => {
      current = false;
      setListening(false);
      subscriptions.then((unlisten) => unlisten.forEach((stop) => stop())).catch(() => {});
    };
  }, [queue]);

  const paused = !listening || isRecording || RECORDING_STATUSES.includes(status);
  useEffect(() => { queue.setPaused(paused); }, [queue, paused]);

  return <SpeakerQueueContext.Provider value={queue}>{children}</SpeakerQueueContext.Provider>;
}

/** null outside the provider */
export function useSpeakerQueue(): SpeakerQueue | null {
  return useContext(SpeakerQueueContext);
}

/** Progress of a meeting that waits for its speakers, or null. */
export function useSpeakerJob(meetingId: string | null | undefined): SpeakerJobStatus | null {
  const queue = useSpeakerQueue();
  const subscribe = useCallback((listener: () => void) => queue?.subscribe(listener) ?? (() => {}), [queue]);
  const read = () => (meetingId && queue?.status(meetingId)) || null;
  return useSyncExternalStore(subscribe, read, () => null);
}
