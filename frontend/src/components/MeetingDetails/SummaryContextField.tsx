import React from 'react';
import { Textarea } from '@/components/ui/textarea';

interface SummaryContextFieldProps {
  value: string;
  onChange: (value: string) => void;
}

/** What the model should know besides the transcript. */
export function SummaryContextField({ value, onChange }: SummaryContextFieldProps) {
  return (
    <Textarea
      aria-label="Context for the summary"
      placeholder="Add context for the summary: people, topic, goal..."
      className="max-h-48 min-h-16"
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  );
}
