import React from 'react';
import type { LiveDictation } from './useLiveDictation';
import { ProgramIcon } from './ProgramIcon';

/** The dictation that is being spoken, where it will stand in the history. As high as a closed DictationCard. */
export function LiveCard({ listening: { mode_name, app_id, app_name } }: { listening: NonNullable<LiveDictation['listening']> }) {
  return (
    <div role="status" className="mx-1.5 rounded-card border border-line bg-card px-4 py-2.5">
      <p className="flex items-center gap-2 text-ink-muted">
        <span aria-hidden="true" className="size-2 shrink-0 rounded-full bg-danger" />
        <span className="italic">Listening...</span>
      </p>
      <p className="mt-1 flex items-center gap-1.5 text-ctl text-ink-muted">
        {app_name && <><ProgramIcon id={app_id} /><span className="truncate">{app_name}</span><span aria-hidden="true">·</span></>}
        <span className="truncate">{mode_name}</span>
      </p>
    </div>
  );
}
