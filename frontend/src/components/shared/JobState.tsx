import React from 'react';
import { Progress } from '@/components/ui/progress';

// States of a long job inside a dialog

interface JobProgressProps {
  /** Null until the first report */
  progress: { progress_percentage: number; message: string } | null;
}

export function JobProgress({ progress }: JobProgressProps) {
  const percent = Math.min(progress?.progress_percentage ?? 0, 100);
  return (
    <div className="space-y-2 py-1">
      <Progress value={percent} aria-label="Progress" className="h-1.5" />
      <div className="flex justify-between gap-4 text-xs text-ink-muted">
        <span className="min-w-0 break-words">{progress?.message || 'Processing audio...'}</span>
        <span className="tabular-nums">{Math.round(percent)}%</span>
      </div>
    </div>
  );
}

export function JobError({ children }: { children: React.ReactNode }) {
  return (
    <p role="alert" className="selectable max-h-48 overflow-y-auto break-words rounded-xl bg-danger-soft p-3 text-sm text-danger-ink">
      {children}
    </p>
  );
}
