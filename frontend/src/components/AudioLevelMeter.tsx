import React from 'react';
import { cn } from '@/lib/utils';

interface AudioLevelMeterProps {
  rmsLevel: number;    // 0.0 to 1.0
  peakLevel: number;   // 0.0 to 1.0
  label: string;
}

// Logarithmic, because quiet speech would hardly be visible otherwise
const toPercent = (level: number) => Math.round(Math.log10(Math.max(0, Math.min(1, level)) * 9 + 1) * 100);

export function AudioLevelMeter({ rmsLevel, peakLevel, label }: AudioLevelMeterProps) {
  const rmsPercent = toPercent(rmsLevel);

  return (
    <div
      role="meter"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={rmsPercent}
      className="relative h-1.5 w-32 overflow-hidden rounded-full bg-raised"
    >
      <div
        className={cn('h-full rounded-full transition-[width] duration-150', rmsPercent < 85 ? 'bg-ok-ink' : 'bg-warn-ink')}
        style={{ width: `${rmsPercent}%` }}
      />
      <div className="absolute inset-y-0 w-px bg-ink" style={{ left: `${toPercent(peakLevel)}%` }} />
    </div>
  );
}
