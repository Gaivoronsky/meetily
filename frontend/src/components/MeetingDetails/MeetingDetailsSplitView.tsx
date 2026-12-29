'use client';

import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { cn } from '@/lib/utils';

const STORAGE_KEY = 'meetily.meetingDetails.transcriptPaneRatio';
/** Until the user moves the divider */
const DEFAULT_TRANSCRIPT_WIDTH = 360;
const MIN_RATIO = 0.3;
const MAX_RATIO = 0.5;
/** Room for the tabs and the toolbar */
const MIN_SUMMARY_WIDTH = 440;

export type MeetingDetailsTab = 'transcript' | 'summary' | 'notes';

const TABS: Array<{ value: MeetingDetailsTab; label: string }> = [
  { value: 'summary', label: 'Summary' },
  { value: 'notes', label: 'Notes' },
  { value: 'transcript', label: 'Transcript' },
];

/** Part of the page that the transcript takes, or null if the user has not chosen it. */
function readStoredRatio(): number | null {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    const n = raw == null ? NaN : Number(raw);
    return Number.isFinite(n) && n >= MIN_RATIO && n <= MAX_RATIO ? n : null;
  } catch {
    return null;
  }
}

function writeStoredRatio(value: number): void {
  try {
    localStorage.setItem(STORAGE_KEY, String(value));
  } catch {
    // Layout persistence is optional.
  }
}

interface MeetingDetailsSplitViewProps {
  summary: ReactNode;
  /** Right of the tabs while the summary is shown */
  summaryToolbar: ReactNode;
  notes: ReactNode;
  transcript: ReactNode;
  /** Above the transcript */
  transcriptToolbar: ReactNode;
  /** Floats over the lower end, and never over a transcript that has its own place */
  player: ReactNode;
  /** Width of the page */
  width: number;
  /** The transcript has its own place on the right. Otherwise it is one of the tabs. */
  isWide: boolean;
  /** Only for a wide page */
  isTranscriptOpen: boolean;
  activeTab: MeetingDetailsTab;
  onTabChange: (tab: MeetingDetailsTab) => void;
}

export function MeetingDetailsSplitView({
  summary,
  summaryToolbar,
  notes,
  transcript,
  transcriptToolbar,
  player,
  width,
  isWide,
  isTranscriptOpen,
  activeTab,
  onTabChange,
}: MeetingDetailsSplitViewProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const [chosenRatio, setChosenRatio] = useState<number | null>(null);
  const maxRatio = Math.max(MIN_RATIO, Math.min(MAX_RATIO, 1 - MIN_SUMMARY_WIDTH / (width || 1)));
  const clampRatio = (value: number) => Math.min(maxRatio, Math.max(MIN_RATIO, value));
  const ratio = clampRatio(chosenRatio ?? DEFAULT_TRANSCRIPT_WIDTH / (width || 1));
  const dragging = useRef(false);

  useEffect(() => {
    setChosenRatio(readStoredRatio());
  }, []);

  const onPointerDown = (event: React.PointerEvent) => {
    event.preventDefault();
    dragging.current = true;
    event.currentTarget.setPointerCapture(event.pointerId);
  };

  const onPointerMove = (event: React.PointerEvent) => {
    if (!dragging.current || !containerRef.current) return;
    const rect = containerRef.current.getBoundingClientRect();
    setChosenRatio(clampRatio((rect.right - event.clientX) / rect.width));
  };

  const onPointerUp = () => {
    if (!dragging.current) return;
    dragging.current = false;
    writeStoredRatio(ratio);
  };

  const onSeparatorKeyDown = (event: React.KeyboardEvent) => {
    // The transcript is on the right: moving the divider to the left makes it wider
    const next =
      event.key === 'ArrowLeft' ? clampRatio(ratio + 0.05) :
      event.key === 'ArrowRight' ? clampRatio(ratio - 0.05) :
      event.key === 'Home' ? MIN_RATIO :
      event.key === 'End' ? maxRatio :
      null;
    if (next === null) return;
    event.preventDefault();
    setChosenRatio(next);
    writeStoredRatio(next);
  };

  // A wide page shows the transcript anyway, and the summary next to it
  const shownTab = isWide && activeTab === 'transcript' ? 'summary' : activeTab;
  const hasTranscriptPane = isWide && isTranscriptOpen;
  // All parts stay mounted: they hold edits and the place in the transcript
  const panel = (isShown: boolean) => cn('mt-0 min-h-0 min-w-0 flex-1 flex-col overflow-hidden', isShown ? 'flex' : 'hidden');

  return (
    <Tabs
      ref={containerRef}
      value={shownTab}
      onValueChange={(value) => onTabChange(value as MeetingDetailsTab)}
      className={cn('relative flex min-h-0 min-w-0 flex-1', !isWide && 'flex-col')}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerUp}
    >
      <div className={cn('flex min-h-0 min-w-0 flex-col', shownTab === 'transcript' ? 'flex-none' : 'flex-1')}>
        <div className="shrink-0 @container">
          <div className="flex h-12 items-center justify-between gap-3 px-4">
            <TabsList>
              {TABS.filter(({ value }) => !isWide || value !== 'transcript').map(({ value, label }) => (
                <TabsTrigger key={value} value={value}>{label}</TabsTrigger>
              ))}
            </TabsList>
            <div className={cn('min-w-0', shownTab !== 'summary' && 'hidden')}>{summaryToolbar}</div>
            {shownTab === 'transcript' && transcriptToolbar}
          </div>
        </div>
        <TabsContent value="summary" forceMount tabIndex={-1} className={panel(shownTab === 'summary')}>
          {summary}
        </TabsContent>
        <TabsContent value="notes" forceMount tabIndex={-1} className={panel(shownTab === 'notes')}>
          {notes}
        </TabsContent>
      </div>

      {hasTranscriptPane && (
        <div
          role="separator"
          aria-orientation="vertical"
          aria-valuenow={Math.round(ratio * 100)}
          aria-valuemin={Math.round(MIN_RATIO * 100)}
          aria-valuemax={Math.round(maxRatio * 100)}
          aria-valuetext={`Transcript panel ${Math.round(ratio * 100)} percent`}
          aria-label="Resize transcript and summary"
          tabIndex={0}
          // The line is thin, the place to grab it is not
          className="relative z-10 w-px shrink-0 cursor-col-resize bg-line transition-colors before:absolute before:inset-y-0 before:-left-1 before:w-[9px] hover:bg-line-strong focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring active:bg-brand-bright"
          onPointerDown={onPointerDown}
          onKeyDown={onSeparatorKeyDown}
        />
      )}
      <TabsContent
        value="transcript"
        forceMount
        tabIndex={-1}
        className={cn(panel(hasTranscriptPane || shownTab === 'transcript'), hasTranscriptPane && 'flex-none')}
        style={hasTranscriptPane ? { width: `${ratio * 100}%`, '--player': '0px' } as React.CSSProperties : undefined}
        {...(isWide && { role: 'region', 'aria-label': 'Transcript' })}
      >
        {hasTranscriptPane && (
          <div className="flex h-12 shrink-0 items-center justify-between pl-5 pr-3">
            <h2 className="text-sm font-medium">Transcript</h2>
            {transcriptToolbar}
          </div>
        )}
        {transcript}
      </TabsContent>
      {/* Always at the same place in the tree, or it would stop when the transcript comes or goes */}
      <div className="absolute bottom-0 left-0" style={{ right: hasTranscriptPane ? `${ratio * 100}%` : 0 }}>{player}</div>
    </Tabs>
  );
}
