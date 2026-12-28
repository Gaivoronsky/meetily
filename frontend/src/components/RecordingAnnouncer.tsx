import { useRecordingState } from '@/contexts/RecordingStateContext';

/** Tells a screen reader on every page that a recording runs or is paused. Without the time, which changes all the time. */
export function RecordingAnnouncer() {
  const { isRecording, isPaused } = useRecordingState();
  return (
    <p role="status" className="sr-only">
      {isRecording ? (isPaused ? 'Recording paused' : 'Recording') : ''}
    </p>
  );
}
