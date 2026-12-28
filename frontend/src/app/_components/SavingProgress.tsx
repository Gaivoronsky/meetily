import { CheckCircle2 } from 'lucide-react';
import { RecorderPanel, RecorderProgress } from '@/components/RecordingControls';
import { RecordingStatus } from '@/contexts/RecordingStateContext';

/** Takes the place of the recorder after a recording has stopped. */
export function SavingProgress({ status }: { status: RecordingStatus }) {
  if (status === RecordingStatus.COMPLETED) {
    return (
      <RecorderPanel>
        <p role="status" className="flex min-h-[44px] items-center gap-3 px-3">
          <CheckCircle2 className="size-4 shrink-0 text-ok-ink" /> Saved. Opening the meeting...
        </p>
      </RecorderPanel>
    );
  }
  return status === RecordingStatus.SAVING
    ? <RecorderProgress text="Saving transcript..." />
    : <RecorderProgress text="Finalizing transcription..." detail="This takes up to a minute. You can open other pages meanwhile." />;
}
