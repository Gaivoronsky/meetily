import React, { useEffect, useRef } from 'react';
import { useMeetingStage } from '@/contexts/MeetingStageContext';
import type { Levels } from '@/lib/meetingLight';
import { watchLevels } from '@/lib/recordingLevels';
import { cn } from '@/lib/utils';
import { MeetingLight, SILENCE } from './MeetingLight';
import { MeetingVeil } from './MeetingVeil';
import { SinkingWords } from './SinkingWords';

/** Nothing in it can be clicked, focused or read out. A text, because React 18 leaves the attribute out if it is `true` */
const INERT: object = { inert: 'true' };

/** The last voices, for the light, which looks at them for every picture */
function useVoices(isHeard: boolean) {
  const levels = useRef<Levels>(SILENCE);
  useEffect(() => {
    if (!isHeard) return;
    const fallSilent = () => { levels.current = SILENCE; };
    const stop = watchLevels((heard) => { levels.current = heard; }, fallSilent);
    return () => {
      stop();
      fallSilent();
    };
  }, [isHeard]);
  return levels;
}

/**
 * The part of the window beside the sidebar: the light, above it the page, and while a new meeting is processed, or somebody
 * waits for a summary, the veil in place of the page. MeetingStageContext decides what is seen. The page is always mounted,
 * because it saves the meeting and starts its summary. Dialogs and messages are outside of this and above all of it.
 */
export function Stage({ children }: { children: React.ReactNode }) {
  const { mood, progress, flash, veil, isSidebarHidden } = useMeetingStage();
  const levels = useVoices(mood === 'voice');
  const page = useRef<HTMLDivElement>(null);
  const isVeiled = veil !== null;
  /** Until the veil came */
  const hadSidebar = useRef(false);
  if (!isVeiled) hadSidebar.current = !isSidebarHidden;
  // Only after a rise
  const isComingOut = mood === 'fade';

  return (
    <main className="relative isolate h-full min-w-0 flex-1 bg-surface">
      {/* While it goes out it is also over the sidebar, which has just come back: it would have an edge there otherwise */}
      <div className={cn('pointer-events-none absolute inset-y-0 right-0', isComingOut ? 'w-screen' : 'w-full')}>
        <MeetingLight mood={mood} progress={progress} flash={flash} levels={levels} />
      </div>
      {/* Always there, because a screen reader only notices what changes in it */}
      <p role="status" className="sr-only">{isComingOut ? 'The meeting is ready' : veil?.caption ?? ''}</p>
      {/* Before the page, so that Tab goes on in the page when the button in it is gone */}
      <MeetingVeil />
      <div
        ref={page}
        {...(isVeiled && INERT)}
        className={cn(
          'relative z-[1] h-full overflow-hidden',
          // It fades out, but its words are gone at once: their copies sink from the same place
          isVeiled && 'invisible opacity-0 transition-[opacity,visibility] duration-500 [&_[data-live-text]]:invisible',
          // As wide as the sidebar, which goes with the veil: the page fades out where it was, and finds its lines there again
          isVeiled && hadSidebar.current && 'ml-[200px]',
          isComingOut && 'out-of-light',
        )}
      >
        {children}
      </div>
      <SinkingWords page={page} isVeiled={isVeiled} />
    </main>
  );
}
