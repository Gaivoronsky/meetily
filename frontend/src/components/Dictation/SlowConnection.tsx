import React from 'react';
import { CloudAlert } from 'lucide-react';
import { useLiveDictation } from './useLiveDictation';

/** A company needs long for a dictation. Goes when it answers, or when it is given up. */
export function SlowConnection() {
  const { slow } = useLiveDictation();
  if (!slow) return null;
  return (
    <div role="status" className="flex items-center gap-4 rounded-card border border-line bg-card px-4 py-3">
      <CloudAlert aria-hidden="true" className="size-4 shrink-0 text-warn-ink" />
      <div className="flex-1">
        <p>Slow connection to {slow}</p>
        <p className="text-ctl text-ink-muted">The sound is saved, and Meetily waits for the text. If {slow} does not answer, the model on this Mac writes it.</p>
      </div>
    </div>
  );
}
