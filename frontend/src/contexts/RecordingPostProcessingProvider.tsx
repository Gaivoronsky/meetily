'use client';

import React, { useEffect, useRef } from 'react';
import { listen } from '@tauri-apps/api/event';
import { toast } from 'sonner';
import { useRecordingStop } from '@/hooks/useRecordingStop';
import { forgetRecordingEvent, rememberRecordingEvent } from '@/lib/calendarEvent';
import { forgetCompanyChoice, rememberCompanyChoice } from '@/lib/companyAfterRecording';
import { forgetContinued, recordingHasStarted } from '@/lib/continueMeeting';
import { forgetRecordingNotes } from '@/lib/recordingNotes';
import { forgetRecordingTitle } from '@/lib/recordingTitle';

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
 * and triggers the full post-processing flow (save to database, navigate)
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

  // A ref and one listener: the handler is a new one after every change of the text. A listener for each of them can stay
  // behind, and then the next recording is saved by a handler that knows only the one before.
  const handleRecordingStopRef = useRef(handleRecordingStop);
  handleRecordingStopRef.current = handleRecordingStop;
  useEffect(() => {
    // The payload is the callApi boolean (true for normal stops)
    const listening = listen<boolean>('recording-stop-complete', ({ payload }) => { void handleRecordingStopRef.current(payload); });
    listening.catch((error) => console.error('[RecordingPostProcessing] Failed to set up event listener:', error));
    return () => { void listening.then((stop) => stop(), () => {}); };
  }, []);

  // A recording can continue a finished meeting. Only here: the hook above is also used by the home page,
  // and a second listener would take the same start for another recording.
  useEffect(() => {
    const started = listen('recording-started', () => {
      forgetRecordingNotes();
      forgetRecordingTitle();
      rememberCompanyChoice();
      rememberRecordingEvent().catch((error) => console.error('The recording has no title from the calendar:', error));
      const meeting = recordingHasStarted();
      if (meeting) toast.info(`This recording continues “${meeting.title}”`);
    });
    const cancelled = listen('recording-cancelled', () => {
      for (const forget of [forgetContinued, forgetCompanyChoice, forgetRecordingNotes, forgetRecordingTitle, forgetRecordingEvent]) forget();
    });
    return () => { for (const listening of [started, cancelled]) void listening.then((stop) => stop()); };
  }, []);

  return <>{children}</>;
}
