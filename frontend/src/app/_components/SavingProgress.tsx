import { CheckCircle2, Loader2 } from 'lucide-react';
import { RecordingStatus } from '@/contexts/RecordingStateContext';

/** The floating panel at the bottom of the text. */
function RecorderPanel({ children }: { children: React.ReactNode }) {
  return (
    <div className="mx-auto w-[440px] max-w-[calc(100%-32px)] shrink-0 rounded-[24px] border border-line-strong bg-popover p-2 shadow-float">
      {children}
    </div>
  );
}

function RecorderProgress({ text, detail }: { text: string; detail?: string }) {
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

/** Below the text after a recording has stopped, for whoever sees the page then. */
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
