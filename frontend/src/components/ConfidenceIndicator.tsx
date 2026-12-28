'use client';

import React from 'react';
import { cn } from '@/lib/utils';

interface ConfidenceIndicatorProps {
  confidence: number;
  showIndicator?: boolean;
}

const LEVELS = [
  { from: 0.8, label: 'High confidence', color: 'bg-ok-ink' },
  { from: 0.7, label: 'Good confidence', color: 'bg-warn-ink' },
  { from: 0.4, label: 'Medium confidence', color: 'bg-warn-ink' },
  { from: 0, label: 'Low confidence', color: 'bg-danger-ink' },
];

/** How sure the model is about a line of the transcript. */
export const ConfidenceIndicator: React.FC<ConfidenceIndicatorProps> = ({ confidence, showIndicator = true }) => {
  if (!showIndicator) return null;

  const { label, color } = LEVELS.find(({ from }) => confidence >= from) ?? LEVELS[LEVELS.length - 1];
  return (
    <span className="flex items-center gap-1.5 whitespace-nowrap tabular-nums">
      <span className={cn('size-1.5 rounded-full', color)} />
      {label}, {(confidence * 100).toFixed(0)}%
    </span>
  );
};
