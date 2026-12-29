'use client';

import React, { useEffect } from 'react';
import { listen } from '@tauri-apps/api/event';
import { toast } from 'sonner';
import { useRecordingStop } from '@/hooks/useRecordingStop';
import { forgetRecordingEvent, rememberRecordingEvent } from '@/lib/calendarEvent';
import { forgetCompanyChoice, rememberCompanyChoice } from '@/lib/companyAfterRecording';
import { forgetContinued, recordingHasStarted } from '@/lib/continueMeeting';
import { forgetRecordingNotes } from '@/lib/recordingNotes';

/**
 * RecordingPostProcessingProvider
 *
 * This provider handles post-processing when recording stops from any source:
 * - Tray menu stop
 * - Global keyboard shortcut
 * - Overlay stop button
 * - Main UI stop button
 *
 * It listens for the 'recording-stop-complete' event from Rust backend
 * and triggers the full post-processing flow (save to database, navigate, analytics)
 * regardless of which page the user is currently on.
 */
export function RecordingPostProcessingProvider({ children }: { children: React.ReactNode }) {
  // No-op functions since the global RecordingStateContext already handles state updates
  // These are only needed for the hook's local component state management
  const setIsRecording = () => { };
  const setIsRecordingDisabled = () => { };

  const {
    handleRecordingStop,
  } = useRecordingStop(setIsRecording, setIsRecordingDisabled);

  useEffect(() => {
    let unlistenFn: (() => void) | undefined;

    const setupListener = async () => {
      try {
        // Listen for recording-stop-complete event from Rust
        unlistenFn = await listen<boolean>('recording-stop-complete', (event) => {
          console.log('[RecordingPostProcessing] Received recording-stop-complete event:', event.payload);

          // Call the post-processing handler
          // event.payload is the callApi boolean (true for normal stops)
          handleRecordingStop(event.payload);
        });

        console.log('[RecordingPostProcessing] Event listener set up successfully');
      } catch (error) {
        console.error('[RecordingPostProcessing] Failed to set up event listener:', error);
      }
    };

    setupListener();

    return () => {
      if (unlistenFn) {
        console.log('[RecordingPostProcessing] Cleaning up event listener');
        unlistenFn();
      }
    };
  }, [handleRecordingStop]);

  // A recording can continue a finished meeting. Only here: the hook above is also used by the home page,
  // and a second listener would take the same start for another recording.
  useEffect(() => {
    const started = listen('recording-started', () => {
      forgetRecordingNotes();
      rememberCompanyChoice();
      rememberRecordingEvent().catch((error) => console.error('The recording has no title from the calendar:', error));
      const meeting = recordingHasStarted();
      if (meeting) toast.info(`This recording continues “${meeting.title}”`);
    });
    const cancelled = listen('recording-cancelled', () => { forgetContinued(); forgetCompanyChoice(); forgetRecordingNotes(); forgetRecordingEvent(); });
    return () => { for (const listening of [started, cancelled]) void listening.then((stop) => stop()); };
  }, []);

  return <>{children}</>;
}
