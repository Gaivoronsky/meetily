'use client';

import React, { createContext, useContext, useState, useEffect, useRef, useCallback, useMemo } from 'react';
import { flushSync } from 'react-dom';
import { recordingService } from '@/services/recordingService';
import { toast } from 'sonner';
import { listen } from '@tauri-apps/api/event';
import { resolveDeviceLabel } from '@/lib/audioDevices';
import { asMessage } from '@/lib/messages';
import { dismissRecordingNotification } from '@/lib/recordingNotification';

/**
 * Recording state synchronized with backend
 * This context provides a single source of truth for recording state
 * that automatically syncs with the Rust backend, solving:
 * 1. Page refresh desync (backend recording but UI shows stopped)
 * 2. Pause state visibility across components
 * 3. Comprehensive state for future features (reconnection, etc.)
 */

// Recording lifecycle status enum
export enum RecordingStatus {
  IDLE = 'idle',                          // Not recording
  STARTING = 'starting',                  // Initiating recording
  RECORDING = 'recording',                // Active recording
  STOPPING = 'stopping',                  // Stop initiated, waiting for backend
  PROCESSING_TRANSCRIPTS = 'processing',  // Transcription completion wait
  SAVING = 'saving',                      // Saving to database
  COMPLETED = 'completed',                // Successfully saved
  ERROR = 'error'                         // Error occurred
}

interface RecordingState {
  isRecording: boolean;           // Is a recording session active
  isPaused: boolean;              // Is the recording paused
  isActive: boolean;              // Is actively recording (recording && !paused)
  activeDuration: number | null;  // Active recording time (excluding pauses), in whole seconds

  // NEW: Lifecycle status
  status: RecordingStatus;
  statusMessage?: string;  // Optional message for current status
}

interface RecordingStateContextType extends RecordingState {
  // NEW: Setters for status management
  setStatus: (status: RecordingStatus, message?: string) => void;

  // Computed helpers (derived from status)
  isStopping: boolean;
  isProcessing: boolean;
  isSaving: boolean;
  isStartingRecording: boolean;
}

const STORAGE_MESSAGE = 'recording-storage';
/** Only the last one is true: a microphone can be lost and come back */
const MICROPHONE_MESSAGE = 'recording-microphone';

/** How often the backend is asked during a recording: for the time that is shown, and in case an event got lost */
const ASK_MS = 500;
const ASK_WHILE_HIDDEN_MS = 10_000;
const isVisible = () => document.visibilityState === 'visible';

const RecordingStateContext = createContext<RecordingStateContextType | null>(null);

export const useRecordingState = () => {
  const context = useContext(RecordingStateContext);
  if (!context) {
    throw new Error('useRecordingState must be used within a RecordingStateProvider');
  }
  return context;
};

export function RecordingStateProvider({ children }: { children: React.ReactNode }) {
  const [state, setState] = useState<RecordingState>({
    isRecording: false,
    isPaused: false,
    isActive: false,
    activeDuration: null,
    status: RecordingStatus.IDLE,  // NEW: Initialize with IDLE status
    statusMessage: undefined,       // NEW: No message initially
  });

  const pollingIntervalRef = useRef<NodeJS.Timeout | null>(null);

  // NEW: Status setter with logging
  const setStatus = useCallback((status: RecordingStatus, message?: string) => {
    console.log(`[RecordingState] Status: ${state.status} → ${status}`, message || '');

    setState(prev => ({
      ...prev,
      status,
      statusMessage: message,
    }));
  }, [state.status, state.isRecording, state.isPaused]);

  /**
   * Sync recording state with backend
   * Called on mount (fixes refresh desync), when the page is seen again, and periodically while recording
   */
  const syncWithBackend = async () => {
    const polling = pollingIntervalRef.current;
    try {
      const backendState = await recordingService.getRecordingState();
      // The recording has begun or ended meanwhile, and nothing would correct this answer soon
      if (polling !== pollingIntervalRef.current) return backendState.is_recording;
      if (!backendState.is_recording) stopPolling();

      const time = backendState.active_duration;
      const next = {
        isRecording: backendState.is_recording,
        isPaused: backendState.is_paused,
        isActive: backendState.is_active,
        activeDuration: time == null ? null : Math.floor(time),
      };
      // Half of the interface is drawn again with a new state
      setState(prev => {
        const isSame = (Object.keys(next) as (keyof typeof next)[]).every(key => prev[key] === next[key]);
        return isSame ? prev : { ...prev, ...next };
      });

      return backendState.is_recording;
    } catch (error) {
      console.error('[RecordingStateContext] Failed to sync with backend:', error);
      // Don't update state on error - keep current state
      return false;
    }
  };

  /**
   * Start polling backend state (called when recording starts)
   */
  const startPolling = () => {
    if (pollingIntervalRef.current) {
      clearInterval(pollingIntervalRef.current);
    }

    pollingIntervalRef.current = setInterval(syncWithBackend, isVisible() ? ASK_MS : ASK_WHILE_HIDDEN_MS);
  };

  /**
   * Stop polling backend state (called when recording stops)
   */
  const stopPolling = () => {
    if (pollingIntervalRef.current) {
      clearInterval(pollingIntervalRef.current);
      pollingIntervalRef.current = null;
    }
  };

  /**
   * Set up event listeners for backend state changes
   */
  useEffect(() => {
    console.log('[RecordingStateContext] Setting up event listeners');
    const unsubscribers: (() => void)[] = [];

    const setupListeners = async () => {
      try {
        // Recording started
        const unlistenStarted = await recordingService.onRecordingStarted(() => {
          console.log('[RecordingStateContext] Recording started event');
          setState(prev => ({
            ...prev,
            isRecording: true,
            isPaused: false,
            isActive: true,
            status: RecordingStatus.RECORDING,  // NEW: Set status to RECORDING
          }));
          startPolling();
        });
        unsubscribers.push(unlistenStarted);

        // Recording starting (startup in progress)
        const unlistenStarting = await recordingService.onRecordingStarting(() => {
          console.log('[RecordingStateContext] Recording starting event');
          setState(prev => prev.status === RecordingStatus.RECORDING
            ? prev
            : { ...prev, status: RecordingStatus.STARTING, statusMessage: 'Starting recording...' });
        });
        unsubscribers.push(unlistenStarting);

        const unlistenShutdown = await listen<{ stage: string }>('recording-shutdown-progress', ({ payload }) => {
          if (payload.stage !== 'stopping_audio') return;
          setState(prev => (prev.status === RecordingStatus.RECORDING ||
            (prev.status === RecordingStatus.IDLE && prev.isRecording))
            ? { ...prev, status: RecordingStatus.STOPPING, statusMessage: 'Stopping recording...' }
            : prev);
        });
        unsubscribers.push(unlistenShutdown);

        // Recording stopped
        const unlistenStopped = await recordingService.onRecordingStopped((payload) => {
          console.log('[RecordingStateContext] Recording stopped event:', payload);
          setState(prev => {
            // Set status to STOPPING if not already in stop flow
            // This ensures smooth UI transition for tray/keyboard stops
            const newStatus = [
              RecordingStatus.STOPPING,
              RecordingStatus.PROCESSING_TRANSCRIPTS,
              RecordingStatus.SAVING
            ].includes(prev.status)
              ? prev.status  // Already in stop flow
              : RecordingStatus.STOPPING;  // New stop, transition smoothly

            return {
              ...prev,
              status: newStatus,
              statusMessage: newStatus === RecordingStatus.STOPPING ? 'Stopping recording...' : prev.statusMessage,
              isRecording: false,
              isPaused: false,
              isActive: false,
              activeDuration: null,
            };
          });
          stopPolling();
          // A hidden window keeps its messages until it is seen
          dismissRecordingNotification();
        });
        unsubscribers.push(unlistenStopped);

        // Recording discarded: nothing is saved, so the state is idle at once
        const unlistenCancelled = await recordingService.onRecordingCancelled(() => {
          console.log('[RecordingStateContext] Recording cancelled event');
          // At once: a start that waited in the recording window is the very next event
          flushSync(() => setState({
            isRecording: false,
            isPaused: false,
            isActive: false,
            activeDuration: null,
            status: RecordingStatus.IDLE,
          }));
          stopPolling();
          dismissRecordingNotification();
        });
        unsubscribers.push(unlistenCancelled);

        const unlistenDiscarded = await recordingService.onRecordingDiscarded((trashed) => {
          if (trashed === false) {
            toast.warning('Recording discarded', { description: 'Its files could not be moved to the Trash and stay in their folder.' });
          } else {
            toast.info('Recording discarded', { description: trashed ? 'Its files are in the Trash.' : undefined });
          }
        });
        unsubscribers.push(unlistenDiscarded);

        // Recording paused
        const unlistenPaused = await recordingService.onRecordingPaused(() => {
          console.log('[RecordingStateContext] Recording paused event');
          setState(prev => ({
            ...prev,
            isPaused: true,
            isActive: false,
          }));
        });
        unsubscribers.push(unlistenPaused);

        // Recording resumed
        const unlistenResumed = await recordingService.onRecordingResumed(() => {
          console.log('[RecordingStateContext] Recording resumed event');
          setState(prev => ({
            ...prev,
            isPaused: false,
            isActive: true,
          }));
        });
        unsubscribers.push(unlistenResumed);

        console.log('[RecordingStateContext] Event listeners set up successfully');
      } catch (error) {
        console.error('[RecordingStateContext] Failed to set up event listeners:', error);
      }
    };

    setupListeners();

    return () => {
      console.log('[RecordingStateContext] Cleaning up event listeners');
      unsubscribers.forEach(unsub => unsub());
      stopPolling();
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    listen<{ error: boolean; title: string; description: string }>('linux-audio-notice', ({ payload: { error, title, description } }) => {
      if (cancelled) return;
      if (error) toast.error(title, { description, duration: 10_000 });
      else toast.info(title, { description, duration: 6000 });
    }).then(fn => { if (cancelled) fn(); else unlisten = fn; }).catch(console.error);
    return () => { cancelled = true; unlisten?.(); };
  }, []);

  // It stays until the user has read it: a meeting without its sound cannot be recorded again
  useEffect(() => {
    const listening = recordingService.onStorageProblem((problem) => {
      if (!problem) {
        toast.dismiss(STORAGE_MESSAGE);
        return;
      }
      const [title, more] = asMessage(problem);
      toast.warning(title, { ...more, id: STORAGE_MESSAGE, duration: Infinity });
    });
    return () => { void listening.then((stop) => stop()); };
  }, []);

  /**
   * Global mic hot-swap UI feedback.
   *
   * The Rust backend emits `mic-device-switched` whenever the recording mic
   * changes without the user picking it — on a successful mid-recording
   * disconnect fallback, and when a selected mic isn't available at start and
   * the backend falls back to the default — and `mic-swap-failed` when
   * mid-recording recovery fails. Nothing else in the app listens for these,
   * so without this effect the switch is silent (or a dead-mic recording).
   * Mounting the listener here surfaces a toast regardless of which page the
   * user is on. Pure UI feedback — no state mutation, no persisted-preference
   * writes.
   */
  // Ref tracks latest isRecording for the mount-once listener below — the
  // effect has [] deps so it can't read state directly (it would capture the
  // initial value). Kept current by this small sync effect.
  const isRecordingRef = useRef(false);
  useEffect(() => {
    isRecordingRef.current = state.isRecording;
  }, [state.isRecording]);

  useEffect(() => {
    // `cancelled` guard prevents leaking a listener when StrictMode/HMR runs
    // cleanup before the async listen(...) registration resolves.
    let cancelled = false;
    let unlistenSwitched: (() => void) | undefined;
    let unlistenFailed: (() => void) | undefined;
    let unlistenMicUnavailable: (() => void) | undefined;
    let unlistenExhausted: (() => void) | undefined;

    const setup = async () => {
      try {
        const fnSwitched = await recordingService.onMicDeviceSwitched(async ({ device_name, device_label }) => {
          console.log('[RecordingStateContext] mic-device-switched →', device_name);
          const label = device_label || await resolveDeviceLabel(device_name);
          // Fires for both cases: a mic that disconnects mid-recording, and a
          // selected mic that wasn't available at start (backend fell back to
          // the default). Copy is worded to be accurate for both.
          toast.info(`Microphone switched to ${label}`, { id: MICROPHONE_MESSAGE, description: 'Only for this recording.', duration: 6000 });
        });
        if (cancelled) { fnSwitched(); return; }
        unlistenSwitched = fnSwitched;

        const fnFailed = await recordingService.onMicSwapFailed(async ({ error, device_name, device_label }) => {
          console.error('[RecordingStateContext] mic-swap-failed →', device_name, error);
          const label = device_label || await resolveDeviceLabel(device_name);
          // Only alarm the user if recording is still active. A Stop clicked
          // during a hot-swap race fails with "Recording manager not
          // available" — expected, not an error worth a toast.
          if (isRecordingRef.current) {
            toast.error('Could not switch the microphone', { id: MICROPHONE_MESSAGE, description: `${label}: ${error}`, duration: 10_000 });
          }
        });
        if (cancelled) { fnFailed(); return; }
        unlistenFailed = fnFailed;

        const fnUnavailable = await recordingService.onMicUnavailable(() => {
          console.log('[RecordingStateContext] mic-unavailable');
          // Fires at recording start, before isRecording flips true, so this
          // is intentionally NOT gated by isRecordingRef.
          toast.error('There is no microphone', { id: MICROPHONE_MESSAGE, description: 'Only the sound of the computer is recorded.', duration: 15_000 });
        });
        if (cancelled) { fnUnavailable(); return; }
        unlistenMicUnavailable = fnUnavailable;

        const fnExhausted = await recordingService.onMicRecoveryExhausted(async ({ device_name, device_label }) => {
          console.error('[RecordingStateContext] mic-recovery-exhausted →', device_name);
          const label = device_label || await resolveDeviceLabel(device_name);
          // Fires mid-recording only — gate on the recording ref like
          // mic-swap-failed so a stale event after Stop doesn't alarm the user.
          if (isRecordingRef.current) {
            toast.error('The recording goes on without a microphone', {
              id: MICROPHONE_MESSAGE,
              description: `${label} does not work any more. To record with a microphone again, stop this recording and start a new one.`,
              duration: 15_000,
            });
          }
        });
        if (cancelled) { fnExhausted(); return; }
        unlistenExhausted = fnExhausted;
      } catch (e) {
        console.error('[RecordingStateContext] Failed to set up hot-swap listeners:', e);
      }
    };

    setup();

    return () => {
      cancelled = true;
      unlistenSwitched?.();
      unlistenFailed?.();
      unlistenMicUnavailable?.();
      unlistenExhausted?.();
    };
  }, []);

  /**
   * Initial sync on mount - CRITICAL for fixing refresh desync bug
   * If backend is recording but UI state is false, this will correct it. The same when the page is seen again.
   */
  useEffect(() => {
    console.log('[RecordingStateContext] Initial mount - syncing with backend');
    let cancelled = false;
    const sync = async () => {
      const isRecording = await syncWithBackend();
      // Without the event `recording-started` nothing else would keep the time running
      if (isRecording && !cancelled && !pollingIntervalRef.current) startPolling();
    };
    const onVisibility = () => {
      if (pollingIntervalRef.current) startPolling();
      if (isVisible()) void sync();
    };
    void sync();
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      cancelled = true;
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, []);

  // NEW: Computed helpers from status
  const contextValue = useMemo(() => ({
    ...state,
    setStatus,
    isStopping: state.status === RecordingStatus.STOPPING,
    isProcessing: state.status === RecordingStatus.PROCESSING_TRANSCRIPTS,
    isSaving: state.status === RecordingStatus.SAVING,
    isStartingRecording: state.status === RecordingStatus.STARTING,
  }), [state, setStatus]);

  return (
    <RecordingStateContext.Provider value={contextValue}>
      {children}
    </RecordingStateContext.Provider>
  );
}
