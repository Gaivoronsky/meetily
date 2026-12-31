/**
 * Recording Service
 *
 * Handles all recording lifecycle Tauri backend calls and events.
 * Pure 1-to-1 wrapper - no error handling changes, exact same behavior as direct invoke/listen calls.
 */

import { forgetWanted } from '@/lib/continueMeeting';
import { invoke } from '@tauri-apps/api/core';
import { listen, UnlistenFn } from '@tauri-apps/api/event';

export type StopOutcome = 'stopped' | 'already_stopping' | 'not_active';

export interface RecordingState {
  is_recording: boolean;
  is_paused: boolean;
  is_active: boolean;
  recording_duration: number | null;
  active_duration: number | null;
}

export interface RecordingStoppedPayload {
  message: string;
  folder_path?: string;
  meeting_name?: string;
}

// Bound the start invoke: > ~40s Bluetooth mic cold-start and ~90s worst-case
// Windows device enumeration, but still finite so a hung native start settles
// the UI into ERROR instead of an eternal STARTING spinner.
const START_TIMEOUT_MS = 120000;

// ponytail: on timeout we only reject — no auto stop_recording. Calling stop
// against a stuck start could itself block; the ERROR state lets the user
// retry and the backend engine-lifecycle lock serializes that retry.
function withStartTimeout<T>(promise: Promise<T>): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = setTimeout(
      () => reject(new Error('Recording start timed out after 120s')),
      START_TIMEOUT_MS
    );
    promise.then(
      (value) => { clearTimeout(timer); resolve(value); },
      (err) => { clearTimeout(timer); reject(err); }
    );
  });
}

/**
 * Recording Service
 * Singleton service for managing recording lifecycle operations
 */
export class RecordingService {
  /**
   * Check if recording is currently active
   * @returns Promise<boolean>
   */
  async isRecording(): Promise<boolean> {
    return invoke<boolean>('is_recording');
  }

  /**
   * Get comprehensive recording state (includes durations)
   * @returns Promise with full recording state
   */
  async getRecordingState(): Promise<RecordingState> {
    return invoke<RecordingState>('get_recording_state');
  }

  /**
   * Get current meeting name
   * @returns Promise<string | null>
   */
  async getRecordingMeetingName(): Promise<string | null> {
    return invoke<string | null>('get_recording_meeting_name');
  }

  /**
   * Start recording (no device configuration)
   * @returns Promise<void>
   */
  async startRecording(): Promise<void> {
    return withStartTimeout(invoke('start_recording'));
  }

  /**
   * Start recording with device configuration and meeting name
   * @param micDeviceName - Microphone device name (null for default)
   * @param systemDeviceName - System audio device name (null for default)
   * @param meetingName - Meeting name/title
   * @returns Promise<void>
   */
  async startRecordingWithDevices(
    micDeviceName: string | null,
    systemDeviceName: string | null,
    meetingName: string
  ): Promise<void> {
    return withStartTimeout(invoke('start_recording_with_devices_and_meeting', {
      micDeviceName,
      systemDeviceName,
      meetingName
    }));
  }

  /**
   * Stop recording and save to file
   * @param savePath - Path to save audio file
   * @returns The shutdown ownership outcome
   */
  async stopRecording(savePath: string): Promise<StopOutcome> {
    return invoke('stop_recording', {
      args: { save_path: savePath }
    });
  }

  /**
   * Pause active recording
   * @returns Promise<void>
   */
  async pauseRecording(): Promise<void> {
    return invoke('pause_recording');
  }

  /**
   * Resume paused recording
   * @returns Promise<void>
   */
  async resumeRecording(): Promise<void> {
    return invoke('resume_recording');
  }

  /**
   * Whether the microphone of the recording has sent nothing for a while (macOS only)
   * @returns Promise<boolean>
   */
  async isMicrophoneSilent(): Promise<boolean> {
    return invoke<boolean>('is_recording_microphone_silent');
  }

  // Event Listeners

  /**
   * Listen for recording-started event
   * @param callback - Function to call when recording starts
   * @returns Promise that resolves to unlisten function
   */
  async onRecordingStarted(callback: () => void): Promise<UnlistenFn> {
    return listen('recording-started', callback);
  }

  /**
   * Listen for recording-starting event (fires when start begins)
   * @param callback - Function to call when recording start begins
   * @returns Promise that resolves to unlisten function
   */
  async onRecordingStarting(callback: () => void): Promise<UnlistenFn> {
    return listen('recording-starting', callback);
  }

  /**
   * Listen for recording-stopped event (with metadata)
   * @param callback - Function to call when recording stops
   * @returns Promise that resolves to unlisten function
   */
  async onRecordingStopped(callback: (payload: RecordingStoppedPayload) => void): Promise<UnlistenFn> {
    return listen<RecordingStoppedPayload>('recording-stopped', (event) => {
      callback(event.payload);
    });
  }

  /**
   * Listen for recording-cancelled event (discarded in the recording window, nothing is saved)
   * @param callback - Function to call when the recording was discarded
   * @returns Promise that resolves to unlisten function
   */
  async onRecordingCancelled(callback: () => void): Promise<UnlistenFn> {
    return listen('recording-cancelled', callback);
  }

  /**
   * Listen for recording-discarded event (after recording-cancelled, when its files are put away)
   * @param callback - Gets whether the folder is in the Trash, or null if there are no files
   * @returns Promise that resolves to unlisten function
   */
  async onRecordingDiscarded(callback: (trashed: boolean | null) => void): Promise<UnlistenFn> {
    return listen<{ trashed: boolean | null }>('recording-discarded', (event) => callback(event.payload.trashed));
  }

  /**
   * Tell the recording window that its start is refused. It ignores this if it did not ask for a start.
   * @param reason - What the user can do
   */
  async reportRefusedStart(reason: string): Promise<void> {
    forgetWanted();
    try {
      await invoke('set_recording_window_phase', { phase: 'refused', message: reason });
    } catch (error) {
      console.error('Failed to update the recording window:', error);
    }
  }

  /**
   * Listen for recording-paused event
   * @param callback - Function to call when recording is paused
   * @returns Promise that resolves to unlisten function
   */
  async onRecordingPaused(callback: () => void): Promise<UnlistenFn> {
    return listen('recording-paused', callback);
  }

  /**
   * Listen for recording-resumed event
   * @param callback - Function to call when recording resumes
   * @returns Promise that resolves to unlisten function
   */
  async onRecordingResumed(callback: () => void): Promise<UnlistenFn> {
    return listen('recording-resumed', callback);
  }

  /**
   * Listen for chunk-drop-warning event (audio buffer overflow)
   * @param callback - Function to call when chunks are dropped
   * @returns Promise that resolves to unlisten function
   */
  async onChunkDropWarning(callback: (warning: string) => void): Promise<UnlistenFn> {
    return listen<string>('chunk-drop-warning', (event) => {
      callback(event.payload);
    });
  }

  /**
   * Listen for speech-detected event (VAD)
   * @param callback - Function to call when speech is detected
   * @returns Promise that resolves to unlisten function
   */
  async onSpeechDetected(callback: () => void): Promise<UnlistenFn> {
    return listen('speech-detected', callback);
  }

  /**
   * Listen for mic-device-switched event (mid-recording mic hot-swap succeeded)
   * @param callback - Function to call when the mic is switched to a new device
   * @returns Promise that resolves to unlisten function
   */
  async onMicDeviceSwitched(callback: (payload: { device_name: string; device_label?: string }) => void): Promise<UnlistenFn> {
    return listen<{ device_name: string; device_label?: string }>('mic-device-switched', (event) => {
      callback(event.payload);
    });
  }

  /**
   * Listen for mic-unavailable event (no usable microphone at recording start —
   * recording proceeds with system audio only)
   * @param callback - Function to call when no microphone is available
   * @returns Promise that resolves to unlisten function
   */
  async onMicUnavailable(callback: () => void): Promise<UnlistenFn> {
    return listen('mic-unavailable', () => {
      callback();
    });
  }

  /**
   * Listen for mic-swap-failed event (mid-recording mic hot-swap failed)
   * @param callback - Function to call when the mic swap fails
   * @returns Promise that resolves to unlisten function
   */
  async onMicSwapFailed(callback: (payload: { error: string; device_name: string; device_label?: string }) => void): Promise<UnlistenFn> {
    return listen<{ error: string; device_name: string; device_label?: string }>('mic-swap-failed', (event) => {
      callback(event.payload);
    });
  }

  /**
   * Listen for recording-storage-problem event (the sound is not saved as it should be)
   * @param callback - Gets the problem, or null when it is over
   * @returns Promise that resolves to unlisten function
   */
  async onStorageProblem(callback: (problem: string | null) => void): Promise<UnlistenFn> {
    return listen<string | null>('recording-storage-problem', (event) => callback(event.payload));
  }

  /**
   * Listen for recording-microphone-silent event (the microphone has sent nothing for a while, or does again)
   * @param callback - Gets whether it is silent now
   * @returns Promise that resolves to unlisten function
   */
  async onMicrophoneSilence(callback: (isSilent: boolean) => void): Promise<UnlistenFn> {
    return listen<boolean>('recording-microphone-silent', (event) => callback(event.payload));
  }

  /**
   * Listen for mic-recovery-exhausted event (mid-recording mic recovery gave up
   * after repeated failures)
   * @param callback - Function to call when mic recovery is exhausted
   * @returns Promise that resolves to unlisten function
   */
  async onMicRecoveryExhausted(callback: (payload: { device_name: string; device_label?: string }) => void): Promise<UnlistenFn> {
    return listen<{ device_name: string; device_label?: string }>('mic-recovery-exhausted', (event) => {
      callback(event.payload);
    });
  }
}

// Export singleton instance
export const recordingService = new RecordingService();
