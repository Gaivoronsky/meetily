"use client";

import { RefObject } from 'react';
import { AlertCircle, Loader2 } from 'lucide-react';
import { BlockNoteSummaryView, BlockNoteSummaryViewRef } from '@/components/AISummary/BlockNoteSummaryView';
import { EmptyStateSummary } from '@/components/EmptyStateSummary';
import { Listener } from '@/components/Listener';
import { cn } from '@/lib/utils';
import { MeetingSummary, Summary } from '@/types';
import { SummaryContextField } from './SummaryContextField';

interface SummaryPanelProps {
  summary: MeetingSummary | null;
  /** Changes when another summary replaces the shown one and its edits */
  summaryVersion: number;
  summaryRef: RefObject<BlockNoteSummaryViewRef>;
  hasSummary: boolean;
  hasTranscript: boolean;
  hasModel: boolean;
  isModelLoading: boolean;
  isGenerating: boolean;
  /** Claude writes the summary, by default or for this meeting */
  isClaude: boolean;
  error: string | null;
  context: string;
  onContextChange: (context: string) => void;
  onGenerate: () => void;
  onSave: (summary: MeetingSummary) => Promise<void>;
  onChange: (summary: Summary) => void;
  onDirtyChange: (isDirty: boolean) => void;
}

export function SummaryPanel({
  summary,
  summaryVersion,
  summaryRef,
  hasSummary,
  hasTranscript,
  hasModel,
  isModelLoading,
  isGenerating,
  isClaude,
  error,
  context,
  onContextChange,
  onGenerate,
  onSave,
  onChange,
  onDirtyChange,
}: SummaryPanelProps) {
  if (!hasSummary && isGenerating) {
    return (
      <div role="status" className="flex flex-1 flex-col items-center justify-center gap-3 p-8 text-sm text-ink-muted">
        {isClaude ? <Listener isWriting className="size-8" /> : <Loader2 className="size-5 animate-spin" />}
        {isClaude ? 'Claude is writing the summary...' : 'Writing the summary...'}
      </div>
    );
  }
  if (!hasSummary) {
    return (
      <div className="min-h-0 flex-1 overflow-y-auto">
        <EmptyStateSummary
          onGenerate={onGenerate}
          hasModel={hasModel}
          hasTranscript={hasTranscript}
          isModelLoading={isModelLoading}
          error={error}
          isClaude={isClaude}
        >
          <SummaryContextField value={context} onChange={onContextChange} />
        </EmptyStateSummary>
      </div>
    );
  }
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {isGenerating && (
        <p role="status" className="flex shrink-0 items-center justify-center gap-2 px-4 pb-2 text-xs text-ink-muted">
          {isClaude ? <Listener isWriting className="size-4" /> : <Loader2 className="size-3.5 animate-spin" />}
          {isClaude ? 'Claude is writing a new summary...' : 'Writing a new summary...'}
        </p>
      )}
      <div className="min-h-0 flex-1 overflow-auto">
        {/* 54 px on both sides are the place for the menu of a block in the editor */}
        <div className="mx-auto w-full max-w-[828px] pb-10 pt-2">
          {error && !isGenerating && (
            <div role="alert" className="mx-[54px] mb-4 flex gap-2 rounded-lg bg-danger-soft px-3 py-2 text-sm text-danger-ink">
              <AlertCircle className="mt-0.5 size-3.5 shrink-0" />
              <p className="selectable min-w-0 break-words">Could not write a new summary. {error}</p>
            </div>
          )}
          <div className={cn('selectable transition-opacity', isGenerating && 'opacity-50')} aria-busy={isGenerating}>
            <BlockNoteSummaryView
              key={summaryVersion}
              ref={summaryRef}
              summaryData={summary}
              editable={!isGenerating}
              onSave={onSave}
              onSummaryChange={onChange}
              onDirtyChange={onDirtyChange}
            />
          </div>
        </div>
      </div>
    </div>
  );
}
