'use client';

import React from 'react';
import { FileText, Loader2, Sparkles } from 'lucide-react';
import { Listener } from '@/components/Listener';
import { Button } from '@/components/ui/button';

/** What a summary would be written from */
export type SummaryBasis = 'transcript' | 'few words' | 'notes' | 'nothing';

const ABOUT: Record<SummaryBasis, string> = {
  transcript: 'Get the key points, decisions and action items from the transcript.',
  'few words': 'Only a few words were said in this meeting, so there is little to summarize.',
  notes: 'This meeting has no transcript. The summary is written from your notes.',
  nothing: 'This meeting has no transcript and no notes, so there is nothing to summarize.',
};

interface EmptyStateSummaryProps {
  onGenerate: () => void;
  hasModel: boolean;
  basis?: SummaryBasis;
  isModelLoading?: boolean;
  error?: string | null;
  /** Claude writes the summary */
  isClaude?: boolean;
  /** Between the text and the button */
  children?: React.ReactNode;
}

export function EmptyStateSummary({
  onGenerate,
  hasModel,
  basis = 'transcript',
  isModelLoading = false,
  error = null,
  isClaude = false,
  children,
}: EmptyStateSummaryProps) {
  const canSummarize = basis !== 'nothing';
  return (
    <div className="flex min-h-full flex-col items-center justify-center p-8 text-center">
      {isClaude && canSummarize
        ? <Listener className="mb-3 size-8" />
        : <FileText aria-hidden="true" strokeWidth={1.5} className="mb-3 size-8 text-ink-faint" />}
      <h2 className="mb-1 text-sm font-medium text-ink">No summary yet</h2>
      <p className="max-w-sm text-balance text-sm text-ink-muted">{ABOUT[basis]}</p>

      {error && (
        <p role="alert" className="selectable mt-4 max-w-sm break-words rounded-lg bg-danger-soft px-3 py-2 text-left text-sm text-danger-ink">
          {error}
        </p>
      )}

      {canSummarize && (
        <>
          {children && <div className="mt-5 w-full max-w-sm">{children}</div>}
          <Button
            variant={isClaude ? 'clay' : 'default'}
            className="mt-4"
            onClick={onGenerate}
            disabled={!hasModel || isModelLoading}
          >
            {isModelLoading ? <Loader2 className="animate-spin" /> : <Sparkles />}
            {error ? 'Retry summary' : 'Generate summary'}
          </Button>
          {!hasModel && <p className="mt-3 text-xs text-warn-ink">Please select a model in Settings first</p>}
        </>
      )}
    </div>
  );
}
