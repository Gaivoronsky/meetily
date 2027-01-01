"use client";

import { ReactNode, RefObject } from 'react';
import { AlertCircle, Loader2 } from 'lucide-react';
import { BlockNoteSummaryView, BlockNoteSummaryViewRef } from '@/components/AISummary/BlockNoteSummaryView';
import { Button } from '@/components/ui/button';
import { useSettings } from '@/contexts/SettingsContext';
import { cn } from '@/lib/utils';
import { MeetingSummary, Summary } from '@/types';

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
  hasModel: boolean;
  isModelLoading: boolean;
  isGenerating: boolean;
  /** Claude writes the summary, by default or for this meeting */
  isClaude: boolean;
  error: string | null;
  /** Reads the saved summary once more. Only there if that has failed: then nobody knows whether there is one */
  onRead?: () => Promise<void>;
  /** Of the meeting, after the first sentence */
  tasks: ReactNode;
  /** Goes to a second of the transcript */
  onShowTime: (second: number) => void;
  /** After an error, if there is no summary yet */
  onTryAgain: () => void;
  /** With the new part of the meeting */
  onRewrite: () => void;
  onSave: (summary: MeetingSummary) => Promise<void>;
  onChange: (summary: Summary) => void;
  onDirtyChange: (isDirty: boolean) => void;
}

/** In place of a summary that could not be written or read */
function NoSummary({ error, hasModel, onRead, onTryAgain }: Pick<SummaryPanelProps, 'error' | 'hasModel' | 'onRead' | 'onTryAgain'>) {
  const { openSettings } = useSettings();
  const problem = onRead ? 'The saved summary could not be read.' : error && `Could not write the summary. ${error}`;
  return (
    <div className="min-h-0 flex-1 overflow-y-auto pb-[var(--player,0px)]">
      <div className="flex min-h-full flex-col items-center justify-center gap-4 p-8 text-sm">
        {problem ? (
          <p role="alert" className="selectable max-w-sm break-words rounded-lg bg-danger-soft px-3 py-2 text-danger-ink">{problem}</p>
        ) : <p className="text-ink-muted">No model is chosen for summaries.</p>}
        <div className="flex gap-2">
          {(onRead || hasModel) && <Button onClick={onRead ?? onTryAgain}>Try again</Button>}
          {!onRead && (
            <Button variant={hasModel ? 'secondary' : 'default'} onClick={() => openSettings('summary')}>
              {hasModel ? 'Choose another model' : 'Choose a model'}
            </Button>
          )}
        </div>
      </div>
    </div>
  );
}

export function SummaryPanel({
  summary,
  summaryVersion,
  summaryRef,
  hasSummary,
  isFirstPartOnly,
  isDirty,
  hasModel,
  isModelLoading,
  isGenerating,
  isClaude,
  error,
  onRead,
  tasks,
  onShowTime,
  onTryAgain,
  onRewrite,
  onSave,
  onChange,
  onDirtyChange,
}: SummaryPanelProps) {
  if (!hasSummary && isGenerating) {
    return (
      <div role="status" className="flex flex-1 flex-col items-center justify-center gap-3 p-8 text-sm text-ink-muted">
        <Loader2 className="size-5 animate-spin" />
        {isClaude ? 'Claude is writing the summary...' : 'Writing the summary...'}
      </div>
    );
  }
  if (!hasSummary) return error || onRead || !hasModel ? <NoSummary {...{ error, hasModel, onRead, onTryAgain }} /> : null;
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {isGenerating && (
        <p role="status" className="flex shrink-0 items-center justify-center gap-2 px-4 pb-2 text-xs text-ink-muted">
          <Loader2 className="size-3.5 animate-spin" />
          {isClaude ? 'Claude is writing a new summary...' : 'Writing a new summary...'}
        </p>
      )}
      <div className="min-h-0 flex-1 overflow-auto">
        {/* 20 px on both sides belong to the editor */}
        <div className="mx-auto w-full max-w-[760px] pb-[calc(20px+var(--player,0px))] pt-1">
          {isFirstPartOnly && !isGenerating && (
            <div className="mx-5 mb-4 flex items-center gap-3 rounded-lg bg-warn-soft px-3 py-2 text-sm text-warn-ink">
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
            <div role="alert" className="mx-5 mb-4 flex gap-2 rounded-lg bg-danger-soft px-3 py-2 text-sm text-danger-ink">
              <AlertCircle className="mt-0.5 size-3.5 shrink-0" />
              <p className="selectable min-w-0 break-words">Could not write a new summary. {error}</p>
            </div>
          )}
          <div className={cn('transition-opacity', isGenerating && 'opacity-50')} aria-busy={isGenerating}>
            <BlockNoteSummaryView
              key={summaryVersion}
              ref={summaryRef}
              summaryData={summary}
              editable={!isGenerating}
              tasks={tasks}
              onShowTime={onShowTime}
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
