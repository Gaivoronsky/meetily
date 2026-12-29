import React from 'react';
import { cn } from '@/lib/utils';

interface AudioLevelMeterProps {
  /** 0 to 1, the newest at the end */
  peaks: number[];
  label: string;
}

// Logarithmic, because quiet speech would hardly be visible otherwise
const toPercent = (level: number) => Math.round(Math.log10(Math.max(0, Math.min(1, level)) * 9 + 1) * 100);

/** The last moments of a sound, drawn as the wave of a dictation in the history. */
export function AudioLevelMeter({ peaks, label }: AudioLevelMeterProps) {
  return (
    <div
      role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={toPercent(peaks[peaks.length - 1] ?? 0)}
      className="flex h-7 w-32 shrink-0 items-center gap-[2px]"
    >
      {peaks.map((peak, index) => (
        <span
          key={index}
          className={cn('flex-1 rounded-full transition-[height] duration-100 ease-out', toPercent(peak) > 95 ? 'bg-warn-ink' : 'bg-ink')}
          style={{ height: Math.max(2, toPercent(peak) * 0.26) }}
        />
      ))}
    </div>
  );
}
