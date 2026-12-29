'use client';

import type { StopOutcome } from '@/services/recordingService';

import { invoke } from '@tauri-apps/api/core';
import { appDataDir } from '@tauri-apps/api/path';
import { useEffect, useState, useRef } from 'react';
import { AlertCircle, Loader2, Mic, Pause, Play, Square, Trash2, X } from 'lucide-react';
import { listen } from '@tauri-apps/api/event';
import { toast } from 'sonner';
import { ConfirmationModal } from '@/components/ConfirmationModel/confirmation-modal';
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { RecordingDot } from '@/components/RecordingStatusBar';
import Analytics from '@/lib/analytics';
import { formatDuration } from '@/lib/time';
import { cn } from '@/lib/utils';
import { useRecordingState } from '@/contexts/RecordingStateContext';
import type { TranscriptionErrorPayload } from '@/services/transcriptService';

interface RecordingControlsProps {
  isRecording: boolean;
  onRecordingStop: (callApi?: boolean) => void;
  onRecordingStart: () => void | Promise<void>;
  onStopInitiated?: () => void; // Called when the native recording has stopped
  isRecordingDisabled: boolean;
  /** A start from the menu bar or from another page is on its way */
  isAutoStarting?: boolean;
  /** What a new recording will contain */
  sources?: string;
  /** Name of the microphone that records */
  microphone?: string;
  /** Why the last recording failed */
  error?: string;
  onDismissError?: () => void;
  /** Other buttons next to "Start recording" */
  children?: React.ReactNode;
}

/** Up to here a recording is discarded without a question, as in the recording window */
const CHEAP_SECONDS = 30;

interface Failure {
  title: string;
  message: string;
}

function describeStartError(message: string): Failure {
  if (message.startsWith('Your saved ') && message.includes('Choose a device in Recording Settings.')) {
    return { title: 'Update the audio device selection', message };
  }
  if (message.includes('microphone') || message.includes('mic') || message.includes('input')) {
    return {
      title: 'Microphone not available',
      message: 'Unable to access your microphone. Please check that:\n• Your microphone is connected\n• The app has microphone permissions\n• No other app is using the microphone',
    };
  }
  if (message.includes('system audio') || message.includes('speaker') || message.includes('output')) {
    return {
      title: 'System audio not available',
      message: 'Unable to capture system audio. Please check that:\n• A virtual audio device (like BlackHole) is installed\n• The app has screen recording permissions (macOS)\n• System audio is properly configured',
    };
  }
  if (message.includes('permission')) {
    return {
      title: 'Permission required',
      message: 'Recording permissions are required. Please:\n• Grant microphone access in System Settings\n• Grant screen recording access for system audio (macOS)\n• Restart the app after granting permissions',
    };
  }
  return {
    title: 'The recording did not start',
    message: `Please check your audio device settings and try again.\n${message}`,
  };
}

/** The floating panel at the bottom of a live transcript. */
export function RecorderPanel({ children }: { children: React.ReactNode }) {
  return (
    <div className="mx-auto w-[440px] max-w-[calc(100%-32px)] shrink-0 rounded-[24px] border border-line-strong bg-popover p-2 shadow-float">
      {children}
    </div>
  );
}

export function RecorderProgress({ text, detail }: { text: string; detail?: string }) {
  return (
    <RecorderPanel>
      <div role="status" className="flex min-h-[44px] items-center gap-3 px-3">
        <Loader2 className="size-4 shrink-0 animate-spin text-ink-muted" />
        <div>
          <p>{text}</p>
          {detail && <p className="text-xs text-ink-muted">{detail}</p>}
        </div>
      </div>
    </RecorderPanel>
  );
}

/** Only a decoration: it does not show the level of the sound. */
function Bars({ isPaused }: { isPaused: boolean }) {
  return (
    <span aria-hidden="true" className="flex h-5 items-center gap-0.5">
      {[6, 12, 18, 10, 16, 20, 12, 7].map((height, index) => (
        <span
          key={index}
          className={cn('w-0.5 rounded-full', isPaused ? 'bg-ink-faint' : 'animate-pulse bg-ink')}
          style={{ height: isPaused ? 3 : height, animationDelay: `${index * 180}ms` }}
        />
      ))}
    </span>
  );
}

/** The card that starts a recording and, during one, the panel that controls it. */
export const RecordingControls: React.FC<RecordingControlsProps> = ({
  isRecording,
  onRecordingStop,
  onRecordingStart,
  onStopInitiated,
  isRecordingDisabled,
  isAutoStarting = false,
  sources = 'Microphone and system audio',
  microphone = 'Default microphone',
  error,
  onDismissError,
  children,
}) => {
  // Use global recording state context for pause state (syncs with tray operations)
  const { isPaused, activeDuration, isStopping: isGloballyStopping, isStartingRecording } = useRecordingState();

  const [isProcessing, setIsProcessing] = useState(false);
  const [isRequested, setIsRequested] = useState(false);
  const [isStopping, setIsStopping] = useState(false);
  const [pauseChange, setPauseChange] = useState<'Pausing...' | 'Resuming...' | null>(null);
  const [isAskingToDiscard, setIsAskingToDiscard] = useState(false);
  const [deviceError, setDeviceError] = useState<Failure | null>(null);
  const isStarting = isRequested || isAutoStarting || isStartingRecording;

  useEffect(() => {
    invoke('is_recording').catch((reason) => {
      console.error('Tauri initialization error:', reason);
      toast.error('Recording is not available', { description: String(reason) });
    });
  }, []);

  const handleStartRecording = async () => {
    if (isStarting) return;
    Analytics.trackButtonClick('start_recording', 'recording_controls');
    setDeviceError(null);
    setIsRequested(true);
    try {
      // Checks the model, shows its own toast or dialog, starts the backend and updates the state
      await onRecordingStart();
    } catch (reason) {
      console.error('Failed to start recording:', reason);
      setDeviceError(describeStartError(reason instanceof Error ? reason.message : String(reason)));
    } finally {
      setIsRequested(false);
    }
  };

  const handleStopRecording = async () => {
    Analytics.trackButtonClick('stop_recording', 'recording_controls');
    if (!isRecording || isStopping || isGloballyStopping || isStartingRecording) return;

    setIsStopping(true);
    setIsProcessing(true);
    try {
      const dataDir = await appDataDir();
      const timestamp = new Date().toISOString().replace(/[:.]/g, '-');
      const result = await invoke<StopOutcome>('stop_recording', {
        args: { save_path: `${dataDir}/recording-${timestamp}.wav` },
      });
      // Only the one who stopped the recording saves it
      if (result !== 'stopped') return;
      onStopInitiated?.();
      setIsProcessing(false);
      Analytics.trackTranscriptionSuccess();
      onRecordingStop(true);
    } catch (reason) {
      console.error('Failed to stop recording:', reason);
      if (String(reason).includes('No recording in progress')) return;
      toast.error('The recording did not stop properly', { description: String(reason) });
      setIsProcessing(false);
      onRecordingStop(false);
    } finally {
      setIsProcessing(false);
      setIsStopping(false);
    }
  };

  const handlePauseOrResume = async () => {
    Analytics.trackButtonClick(isPaused ? 'resume_recording' : 'pause_recording', 'recording_controls');
    if (!isRecording || pauseChange) return;

    setPauseChange(isPaused ? 'Resuming...' : 'Pausing...');
    try {
      // RecordingStateContext learns the new state from an event
      await invoke(isPaused ? 'resume_recording' : 'pause_recording');
    } catch (reason) {
      console.error('Failed to pause or resume recording:', reason);
      toast.error(isPaused ? 'Could not resume the recording' : 'Could not pause the recording', { description: String(reason) });
    } finally {
      setPauseChange(null);
    }
  };

  // The question belongs to this recording and not to the next one
  useEffect(() => {
    if (!isRecording) setIsAskingToDiscard(false);
  }, [isRecording]);

  const handleDiscard = async () => {
    setIsAskingToDiscard(false);
    Analytics.trackButtonClick('discard_recording', 'recording_controls');
    try {
      // The event `recording-cancelled` tells everybody
      await invoke<StopOutcome>('cancel_recording');
    } catch (reason) {
      console.error('Failed to discard the recording:', reason);
      toast.error('Could not discard the recording', { description: String(reason) });
    }
  };

  // A ref, so that no event is missed while the handler changes
  const onRecordingStopRef = useRef(onRecordingStop);
  onRecordingStopRef.current = onRecordingStop;

  // The message itself is shown by useModalState
  useEffect(() => {
    const listening = listen<TranscriptionErrorPayload>('transcription-error', ({ payload }) => {
      console.error('Transcription error received:', payload);
      Analytics.trackTranscriptionError(payload.userMessage || payload.error);
      setIsProcessing(false);
      if (payload.phase === 'active') onRecordingStopRef.current(false);
    });
    return () => { void listening.then((stop) => stop()); };
  }, []);

  if (isProcessing || isGloballyStopping) return <RecorderProgress text="Processing recording..." />;

  if (isRecording) {
    const isBusy = pauseChange !== null || isStopping;
    return (
      <RecorderPanel>
        <div className="flex h-11 items-center gap-2.5 px-3">
          <RecordingDot isPaused={isPaused} />
          <span className="text-lg font-medium tabular-nums">{formatDuration(activeDuration ?? 0)}</span>
          <span className={isPaused ? 'text-warn-ink' : 'text-ink-muted'}>{isPaused ? 'Paused' : 'Recording'}</span>
          <span className="ml-auto"><Bars isPaused={isPaused} /></span>
        </div>
        <div className="flex h-11 items-center gap-2 rounded-b-[16px] rounded-t-md bg-[var(--field)] pl-3 pr-2">
          <Mic aria-hidden="true" className="size-3.5 shrink-0 text-ink-muted" />
          <span className="min-w-0 flex-1 truncate text-ink-muted" title={microphone}>{microphone}</span>
          <Button
            variant="ghost" size="icon" title="Discard recording" aria-label="Discard recording" disabled={isBusy}
            onClick={() => ((activeDuration ?? 0) < CHEAP_SECONDS ? handleDiscard() : setIsAskingToDiscard(true))}
          >
            <Trash2 />
          </Button>
          <Button variant="secondary" onClick={handlePauseOrResume} disabled={isBusy}>
            {isPaused ? <Play fill="currentColor" /> : <Pause fill="currentColor" />}
            {pauseChange ?? (isPaused ? 'Resume' : 'Pause')}
          </Button>
          <Button variant="destructive" onClick={handleStopRecording} disabled={isBusy || isStartingRecording}>
            <Square fill="currentColor" /> Stop
          </Button>
        </div>
        <ConfirmationModal
          isOpen={isAskingToDiscard} onConfirm={handleDiscard} onCancel={() => setIsAskingToDiscard(false)}
          title="Discard this recording?" action="Discard" text="It does not become a meeting, and its files go to the Trash."
        />
      </RecorderPanel>
    );
  }

  const failure = deviceError ?? (error ? { title: 'Recording problem', message: error } : null);
  return (
    <div className="space-y-2">
      <div className="flex min-h-[60px] items-center gap-2 rounded-b-card rounded-t-sm border border-line bg-card px-4 py-3">
        <div className="min-w-0 flex-1">
          <h2 className="font-medium">New recording</h2>
          <p className="text-xs text-ink-muted" role="status">
            {isStarting ? 'Connecting to the audio devices. Bluetooth can take a while.' : sources}
          </p>
        </div>
        {children}
        <Button onClick={handleStartRecording} disabled={isStarting || isRecordingDisabled}>
          {isStarting ? <Loader2 className="animate-spin" /> : <Mic />}
          {isStarting ? 'Starting...' : 'Start recording'}
        </Button>
      </div>

      {failure && (
        <Alert variant="destructive" className="!rounded-card">
          <AlertCircle />
          <Button
            variant="ghost" size="icon" aria-label="Close alert" className="absolute right-2 top-2 !pl-0"
            onClick={() => {
              setDeviceError(null);
              onDismissError?.();
            }}
          >
            <X />
          </Button>
          <AlertTitle>{failure.title}</AlertTitle>
          <AlertDescription className="selectable break-words pr-8 text-ink-muted">
            {failure.message.split('\n').map((line) => <p key={line}>{line}</p>)}
          </AlertDescription>
        </Alert>
      )}
    </div>
  );
};
