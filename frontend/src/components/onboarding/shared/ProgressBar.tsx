import React from 'react';

interface ProgressBarProps {
  /** 0 to 100 */
  value: number;
  label: string;
}

export function ProgressBar({ value, label }: ProgressBarProps) {
  return (
    <div
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(value)}
      className="h-1.5 w-full rounded-full bg-[var(--field)]"
    >
      <div
        className="h-full rounded-full bg-gradient-to-r from-sky to-[#85f5ff] shadow-[0_0_14px_rgba(102,198,251,.45)] transition-[width] duration-300"
        style={{ width: `${value}%` }}
      />
    </div>
  );
}
