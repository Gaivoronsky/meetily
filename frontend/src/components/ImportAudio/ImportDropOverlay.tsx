import React from 'react';
import { FileAudio } from 'lucide-react';
import { getAudioFormatsDisplayList } from '@/constants/audioFormats';

interface ImportDropOverlayProps {
  visible: boolean;
}

export function ImportDropOverlay({ visible }: ImportDropOverlayProps) {
  if (!visible) return null;

  return (
    <div className="pointer-events-none fixed inset-0 z-[60] bg-[var(--shade)] p-4 backdrop-blur-md duration-150 animate-in fade-in-0">
      <div className="flex h-full flex-col items-center justify-center gap-1 rounded-2xl border-2 border-dashed border-ink-faint text-center">
        <FileAudio aria-hidden="true" className="mb-3 size-10 text-brand-ink" strokeWidth={1.5} />
        <p className="text-xl font-semibold">Drop the file to import it</p>
        <p className="text-sm text-ink-muted">{getAudioFormatsDisplayList()}</p>
      </div>
    </div>
  );
}
