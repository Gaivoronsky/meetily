"use client";

import { RefObject } from 'react';
import { AlertCircle, Loader2 } from 'lucide-react';
import { BlockNoteSummaryView, BlockNoteSummaryViewRef } from '@/components/AISummary/BlockNoteSummaryView';
import { EmptyStateSummary, type SummaryBasis } from '@/components/EmptyStateSummary';
import { Listener } from '@/components/Listener';
import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';
import { MeetingSummary, Summary } from '@/types';
import { SummaryContextField } from './SummaryContextField';

interface SummaryPanelProps {
  summary: MeetingSummary | null;
  /** Changes when another summary replaces the shown one and its edits */
  summaryVersion: number;
  summaryRef: RefObject<BlockNoteSummaryViewRef>;
  hasSummary: boolean;
  /** The meeting was continued after the summary was written */
  isFirstPartOnly: boolean;
  /** Changes by hand that are not saved yet would be lost */
  isDirty: boolean;
  basis: SummaryBasis;
  hasModel: boolean;
  isModelLoading: boolean;
  isGenerating: boolean;
  /** Claude writes the summary, by default or for this meeting */
  isClaude: boolean;
  error: string | null;
  context: string;
  onContextChange: (context: string) => void;
  onGenerate: () => void;
  /** With the new part of the meeting */
  onRewrite: () => void;
  onSave: (summary: MeetingSummary) => Promise<void>;
  onChange: (summary: Summary) => void;
  onDirtyChange: (isDirty: boolean) => void;
}

export function SummaryPanel({
  summary,
  summaryVersion,
  summaryRef,
  hasSummary,
  isFirstPartOnly,
  isDirty,
  basis,
  hasModel,
  isModelLoading,
  isGenerating,
  isClaude,
  error,
  context,
  onContextChange,
  onGenerate,
  onRewrite,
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
      <div className="min-h-0 flex-1 overflow-y-auto pb-[var(--player,0px)]">
        <EmptyStateSummary
          onGenerate={onGenerate}
          hasModel={hasModel}
          basis={basis}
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
        <div className="mx-auto w-full max-w-[828px] pb-[calc(40px+var(--player,0px))] pt-2">
          {isFirstPartOnly && !isGenerating && (
            <div className="mx-[54px] mb-4 flex items-center gap-3 rounded-lg bg-warn-soft px-3 py-2 text-sm text-warn-ink">
              <p className="min-w-0 flex-1">
                This summary is about the first part only. A new one includes the rest, and this one stays in the earlier summaries.
              </p>
              <Button
                size="sm"
                variant="secondary"
                disabled={isDirty || isModelLoading || !hasModel}
                title={isDirty ? 'Save your changes first' : undefined}
                onClick={onRewrite}
              >
                Write it again
              </Button>
            </div>
          )}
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
