'use client';

import React, { createContext, useCallback, useContext, useEffect, useState, useSyncExternalStore } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { toast } from 'sonner';
import { useConfig } from '@/contexts/ConfigContext';
import { RecordingStatus, useRecordingState } from '@/contexts/RecordingStateContext';
import { useUnfinished } from '@/hooks/useUnfinished';
import { companyOf, type SpeakerJob, type SpeakerJobStatus, SpeakerQueue } from '@/lib/speakerQueue';
import { asSentence } from '@/lib/messages';
import { rememberedText, onFirstVoice } from '@/lib/voices';

export const SpeakerQueueContext = createContext<SpeakerQueue | null>(null);

const RECORDING_STATUSES = [
  RecordingStatus.STARTING,
  RecordingStatus.RECORDING,
  RecordingStatus.STOPPING,
  RecordingStatus.PROCESSING_TRANSCRIPTS,
  RecordingStatus.SAVING,
];

export const backend = {
  start: async ({ meetingId, folderPath, language, model, provider, company, onlyText }: SpeakerJob) => {
    await invoke('start_retranscription_command', {
      meetingId,
      meetingFolderPath: folderPath,
      language: company ? company.language : language,
      model,
      provider,
      companyModel: company?.model ?? null,
      // The text of the recording stays then
      companyOrNothing: true,
      identifySpeakers: company?.withSpeakers ?? !onlyText,
      speakerCount: null,
      afterRecording: onlyText?.from ?? 0,
    });
  },
  cancel: () => invoke<void>('cancel_retranscription_command'),
  isBusy: async () => (
    await invoke<boolean>('is_retranscription_in_progress_command')
    || await invoke<boolean>('is_import_in_progress_command')
  ),
};

/** The answer of retranscription.rs for a recording in which nobody speaks. That is no failure. */
const NOBODY_SPEAKS = 'No speech detected in audio file';

export function notifyFinished(job: SpeakerJob, error: string | null) {
  const { title } = job;
  const company = companyOf(job);
  const reason = error && asSentence(error);
  if (company && error === null) {
    toast.success(`${company} has written the transcript`, { description: title });
  } else if (company) {
    toast.error(`${company} has not written the transcript`, {
      description: `${title}: ${reason} The text of the recording stays.${job.company?.withSpeakers ? ' The speakers are identified on this computer.' : ''}`,
      duration: 15_000,
    });
  } else if (job.onlyText || error === NOBODY_SPEAKS) {
    // Nobody has asked for it, and the text of the recording is there
    if (error !== null) console.warn('Nothing was written after a recording:', error);
  } else if (error === null) {
    toast.success('Speakers identified', { description: title });
  } else {
    toast.error('Could not identify the speakers', {
      description: `${title}: ${reason} The transcript was not changed.`,
      duration: 15_000,
    });
  }
}

/**
 * Nobody is recognized in new meetings without their speakers. So with the first voice of all the user is offered to have
 * them identified after every recording, and the message waits for an answer.
 */
async function tellFirstVoice(name: string, isIdentifying: boolean, turnOn: () => void) {
  // Null if that is not known
  const savesSound = await invoke<{ auto_save: boolean }>('get_recording_preferences').then(({ auto_save }) => auto_save, () => null);
  // Without the recordings the setting is shown as off, and cannot be switched on
  if (isIdentifying && savesSound !== false) {
    toast.success(rememberedText(name));
    return;
  }
  toast.success(rememberedText(name), {
    description: 'To recognize people in new meetings, Tandem has to identify the speakers after every recording.',
    duration: Infinity,
    action: savesSound ? { label: 'Turn on', onClick: turnOn } : undefined,
  });
}

/** What is done with new recordings in the background, on whichever page the user is, see lib/speakerQueue.ts. */
export function SpeakerQueueProvider({ children }: { children: React.ReactNode }) {
  const { isRecording, status } = useRecordingState();
  const { companyAfterRecording, identifySpeakersAfterRecording, setIdentifySpeakersAfterRecording } = useConfig();
  const [queue] = useState(() => new SpeakerQueue(backend, notifyFinished));
  const [listening, setListening] = useState(false);

  useEffect(() => {
    const subscriptions = Promise.all([
      listen<{ meeting_id: string; progress_percentage: number; stage: string }>('retranscription-progress', ({ payload }) => {
        queue.handleProgress(payload.meeting_id, payload.progress_percentage, payload.stage);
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
  useEffect(() => { queue.setCompany(companyAfterRecording); }, [queue, companyAfterRecording]);
  // A meeting that is just saved gets its page a moment later, and its job can wait before it begins
  const isBusy = useSyncExternalStore(queue.subscribe, queue.isBusy, () => false);
  useUnfinished('meeting', isBusy || status === RecordingStatus.COMPLETED);
  useEffect(() => onFirstVoice((name) => {
    void tellFirstVoice(name, identifySpeakersAfterRecording, () => setIdentifySpeakersAfterRecording(true));
  }), [identifySpeakersAfterRecording, setIdentifySpeakersAfterRecording]);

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
