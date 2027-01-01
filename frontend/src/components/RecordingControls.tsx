'use client';

import type { StopOutcome } from '@/services/recordingService';

import { invoke } from '@tauri-apps/api/core';
import { appDataDir } from '@tauri-apps/api/path';
import { useEffect, useState } from 'react';
import { AlertCircle, Loader2, Mic, Pause, Play, Square, Trash2, X } from 'lucide-react';
import { toast } from 'sonner';
import { ConfirmationModal } from '@/components/ConfirmationModel/confirmation-modal';
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { useRecordingState } from '@/contexts/RecordingStateContext';
import { asSentence } from '@/lib/messages';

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

/** How Rust begins most of them */
const START_FAILED = /^(Failed to start recording: )+/;

function describeStartError(error: string): Failure {
  const message = error.replace(START_FAILED, '');
  if (message.startsWith('Your saved ') && message.includes('Choose a device in Settings > Sound.')) {
    return { title: 'Could not find the saved audio device', message };
  }
  if (message.includes('microphone') || message.includes('mic') || message.includes('input')) {
    return {
      title: 'Could not use the microphone',
      message: 'Check that:\n• It is connected\n• Your system allows Tandem to use it\n• No other app has taken it over',
    };
  }
  if (message.includes('system audio') || message.includes('speaker') || message.includes('output')) {
    return {
      title: 'Could not record the sound of the computer',
      message: 'Check that:\n• On a Mac, Tandem is allowed in System Settings > Privacy & Security > Screen & System Audio Recording, or there is a virtual audio device such as BlackHole\n• The right devices are chosen in Settings > Sound',
    };
  }
  if (message.includes('permission')) {
    return {
      title: 'Could not record without permission',
      message: 'In the settings of your system:\n• Allow Tandem to use the microphone\n• On a Mac, allow it also under Screen & System Audio Recording, for the sound of the computer\nThen start Tandem again.',
    };
  }
  return {
    title: 'Could not start the recording',
    message: `${asSentence(message)}\nYou can check your devices in Settings > Sound, and try again.`,
  };
}

/** The card that starts a recording and, during one, the buttons in the header of the page that control it. */
export const RecordingControls: React.FC<RecordingControlsProps> = ({
  isRecording,
  onRecordingStop,
  onRecordingStart,
  onStopInitiated,
  isRecordingDisabled,
  isAutoStarting = false,
  sources = 'Microphone and system audio',
  error,
  onDismissError,
  children,
}) => {
  // Use global recording state context for pause state (syncs with tray operations)
  const { isPaused, activeDuration, isStopping: isGloballyStopping, isStartingRecording } = useRecordingState();

  const [isRequested, setIsRequested] = useState(false);
  const [isStopping, setIsStopping] = useState(false);
  const [isChangingPause, setIsChangingPause] = useState(false);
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
    if (!isRecording || isStopping || isGloballyStopping || isStartingRecording) return;

    setIsStopping(true);
    try {
      const dataDir = await appDataDir();
      const timestamp = new Date().toISOString().replace(/[:.]/g, '-');
      const result = await invoke<StopOutcome>('stop_recording', {
        args: { save_path: `${dataDir}/recording-${timestamp}.wav` },
      });
      // Only the one who stopped the recording saves it
      if (result !== 'stopped') return;
      onStopInitiated?.();
      onRecordingStop(true);
    } catch (reason) {
      console.error('Failed to stop recording:', reason);
      if (String(reason).includes('No recording in progress')) return;
      toast.error('The recording did not stop properly', { description: String(reason), duration: 15_000 });
      onRecordingStop(false);
    } finally {
      setIsStopping(false);
    }
  };

  const handlePauseOrResume = async () => {
    if (!isRecording || isChangingPause) return;

    setIsChangingPause(true);
    try {
      // RecordingStateContext learns the new state from an event
      await invoke(isPaused ? 'resume_recording' : 'pause_recording');
    } catch (reason) {
      console.error('Failed to pause or resume recording:', reason);
      toast.error(isPaused ? 'Could not resume the recording' : 'Could not pause the recording', { description: String(reason) });
    } finally {
      setIsChangingPause(false);
    }
  };

  // The question belongs to this recording and not to the next one
  useEffect(() => {
    if (!isRecording) setIsAskingToDiscard(false);
  }, [isRecording]);

  const handleDiscard = async () => {
    setIsAskingToDiscard(false);
    try {
      // The event `recording-cancelled` tells everybody
      await invoke<StopOutcome>('cancel_recording');
    } catch (reason) {
      console.error('Failed to discard the recording:', reason);
      toast.error('Could not discard the recording', { description: String(reason), duration: 10_000 });
    }
  };

  // The page tells what goes on, or the veil over it. The one who has stopped the recording still waits here for the answer
  if (isGloballyStopping) return null;

  if (isRecording) {
    const isBusy = isChangingPause || isStopping;
    const pauseName = isPaused ? 'Resume recording' : 'Pause recording';
    return (
      // In the header of the page, see RecordingHeader. It has 49 px above its line, and its own button on the right
      <div className="absolute right-12 top-0 flex h-[49px] items-center gap-2">
        <Button
          variant="glass" size="icon" title="Discard recording" aria-label="Discard recording" disabled={isBusy}
          onClick={() => ((activeDuration ?? 0) < CHEAP_SECONDS ? handleDiscard() : setIsAskingToDiscard(true))}
        >
          <Trash2 />
        </Button>
        <Button variant="glass" size="icon" title={pauseName} aria-label={pauseName} disabled={isBusy} onClick={handlePauseOrResume}>
          {isPaused ? <Play fill="currentColor" /> : <Pause fill="currentColor" />}
        </Button>
        <Button
          variant="glass" size="icon" title="Stop recording" aria-label="Stop recording" className="text-danger-ink"
          disabled={isBusy || isStartingRecording} onClick={handleStopRecording}
        >
          <Square fill="currentColor" />
        </Button>
        <ConfirmationModal
          isOpen={isAskingToDiscard} onConfirm={handleDiscard} onCancel={() => setIsAskingToDiscard(false)}
          title="Discard this recording?" action="Discard" text="It does not become a meeting, and its files go to the Trash."
        />
      </div>
    );
  }

  const failure = deviceError
    ?? (!error ? null : START_FAILED.test(error) ? describeStartError(error) : { title: 'Recording problem', message: error });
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
