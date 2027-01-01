'use client';

import { useEffect, useRef, useState, type ReactNode } from 'react';
import { X } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';

const STORAGE_KEY = 'tandem.meetingDetails.sideRatio';
/** Until the user moves the divider */
const DEFAULT_SIDE_WIDTH = 480;
/** Room for the toolbar of the summary */
const MIN_SIDE_WIDTH = 400;
/** Room for the player */
const MIN_TRANSCRIPT_WIDTH = 360;
/** A narrower page shows the transcript or what is beside it. The sidebar is not a part of the page. */
export const WIDE_PAGE = MIN_SIDE_WIDTH + MIN_TRANSCRIPT_WIDTH;

/** What the buttons in the header of a meeting open. At first there is only the transcript. */
export type MeetingSide = 'summary' | 'notes' | 'tasks';
const TITLES: Record<MeetingSide, string> = { summary: 'Summary', notes: 'Notes', tasks: 'Tasks' };

/** Part of the page that the side takes, or null if the user has not chosen it. */
function readStoredRatio(): number | null {
  try {
    const n = Number(localStorage.getItem(STORAGE_KEY));
    return n > 0 && n < 1 ? n : null;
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
  transcript: ReactNode;
  /** Above the transcript */
  transcriptToolbar: ReactNode;
  summary: ReactNode;
  /** Above the summary */
  summaryToolbar: ReactNode;
  notes: ReactNode;
  /** Beside the title of the notes */
  notesReaders: ReactNode;
  /** Above the notes */
  notesToolbar: ReactNode;
  tasks: ReactNode;
  /** Above the tasks */
  tasksToolbar: ReactNode;
  /** Floats over the lower end, and never over what is open beside the transcript */
  player: ReactNode;
  /** Width of the page */
  width: number;
  side: MeetingSide | null;
  onClose: () => void;
}

export function MeetingDetailsSplitView({ transcript, transcriptToolbar, summary, summaryToolbar, notes, notesReaders, notesToolbar, tasks, tasksToolbar, player, width, side, onClose }: MeetingDetailsSplitViewProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const [chosenRatio, setChosenRatio] = useState<number | null>(null);
  const isWide = width >= WIDE_PAGE;
  const minRatio = MIN_SIDE_WIDTH / (width || 1);
  const maxRatio = 1 - MIN_TRANSCRIPT_WIDTH / (width || 1);
  const clampRatio = (value: number) => Math.min(maxRatio, Math.max(minRatio, value));
  const ratio = clampRatio(chosenRatio ?? DEFAULT_SIDE_WIDTH / (width || 1));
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
    // The side is on the right: moving the divider to the left makes it wider
    const next =
      event.key === 'ArrowLeft' ? clampRatio(ratio + 0.05) :
      event.key === 'ArrowRight' ? clampRatio(ratio - 0.05) :
      event.key === 'Home' ? minRatio :
      event.key === 'End' ? maxRatio :
      null;
    if (next === null) return;
    event.preventDefault();
    setChosenRatio(next);
    writeStoredRatio(next);
  };

  const isBeside = isWide && side !== null;
  // Something is in the page also while all of it is closed
  const title = TITLES[side ?? 'summary'];
  const sideWidth = `${ratio * 100}%`;
  // All parts stay mounted: they hold edits and the place in the transcript
  const panel = (isShown: boolean) => cn('min-h-0 min-w-0 flex-1 flex-col overflow-hidden', isShown ? 'flex' : 'hidden');

  return (
    <div
      ref={containerRef}
      className="relative flex min-h-0 min-w-0 flex-1"
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerUp}
    >
      <section
        aria-label="Transcript"
        className={panel(isWide || side === null)}
        // Its lines are not longer than one can read, and in the middle of a wide page
        style={{ '--transcript-side': 'max(20px, calc(50% - 380px))' } as React.CSSProperties}
      >
        <div className="flex h-12 shrink-0 items-center justify-between px-[var(--transcript-side)]">
          <h2 className="text-sm font-medium">Transcript</h2>
          {transcriptToolbar}
        </div>
        {transcript}
      </section>

      {isBeside && (
        <div
          role="separator"
          aria-orientation="vertical"
          aria-valuenow={Math.round(ratio * 100)}
          aria-valuemin={Math.round(minRatio * 100)}
          aria-valuemax={Math.round(maxRatio * 100)}
          aria-valuetext={`${title} ${Math.round(ratio * 100)} percent`}
          aria-label="Resize what is beside the transcript"
          tabIndex={0}
          // The line is thin, the place to grab it is not
          className="relative z-10 w-px shrink-0 cursor-col-resize bg-line transition-colors before:absolute before:inset-y-0 before:-left-1 before:w-[9px] hover:bg-line-strong focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring active:bg-brand-bright"
          onPointerDown={onPointerDown}
          onKeyDown={onSeparatorKeyDown}
        />
      )}
      <section
        aria-label={title}
        className={cn(panel(side !== null), isBeside && 'flex-none duration-150 ease-out animate-in fade-in slide-in-from-right-2 motion-reduce:animate-none')}
        style={isBeside ? { width: sideWidth, '--player': '0px' } as React.CSSProperties : undefined}
      >
        <div className="shrink-0 @container">
          <div className="flex h-12 items-center gap-2 pl-5 pr-3">
            <div className="flex flex-1 items-center">
              <h2 className="text-sm font-medium">{title}</h2>
              {side === 'notes' && notesReaders}
            </div>
            {/* Mounted also without a summary to see: it has the dialog for the model */}
            <div className={cn('min-w-0', side !== 'summary' && 'hidden')}>{summaryToolbar}</div>
            {side === 'notes' && notesToolbar}
            {side === 'tasks' && tasksToolbar}
            <Button variant="ghost" size="icon" title="Close" aria-label={`Close the ${title.toLowerCase()}`} onClick={onClose}><X /></Button>
          </div>
        </div>
        <div className={panel(side === 'summary')}>{summary}</div>
        <div className={panel(side === 'notes')}>{notes}</div>
        <div className={panel(side === 'tasks')}>{tasks}</div>
      </section>
      {/* Always at the same place in the tree, or it would stop when the side comes or goes */}
      <div className="absolute bottom-0 left-0" style={{ right: isBeside ? sideWidth : 0 }}>{player}</div>
    </div>
  );
}
