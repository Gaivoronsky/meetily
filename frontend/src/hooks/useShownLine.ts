import { useCallback, useEffect, useRef, useState } from 'react';
import type { Virtualizer } from '@tanstack/react-virtual';
import type { TranscriptSegmentData } from '@/types';

/** Long enough to find it with the eyes */
const MARKED_MS = 3000;

interface UseShownLineProps {
  /** Where the address of the page leads */
  shownId: string | null;
  /** Another number for going there again */
  shownTimes: number;
  segments: TranscriptSegmentData[];
  /** Not while the list has no height, because a narrow page shows something else instead */
  isVisible: boolean;
  /** Missing for a short list, in which every row is in the page */
  virtualizer?: Virtualizer<HTMLDivElement, Element>;
}

/** Goes to a line once for each number, as soon as it is loaded and can be seen, and marks it for a moment. After the user has scrolled it is too late. */
export function useShownLine({ shownId, shownTimes, segments, isVisible, virtualizer }: UseShownLineProps) {
  const [markedId, setMarkedId] = useState<string | null>(null);
  /** Until the list shows it, or the user has scrolled */
  const waitingRef = useRef<string | null>(null);

  useEffect(() => {
    waitingRef.current = shownId;
    setMarkedId(null);
  }, [shownId, shownTimes]);

  // Below the effect that says what to wait for
  useEffect(() => {
    if (!waitingRef.current || !isVisible) return;
    const index = segments.findIndex(({ id }) => id === waitingRef.current);
    if (index < 0) return;
    const { id } = segments[index];
    waitingRef.current = null;
    if (virtualizer) virtualizer.scrollToIndex(index, { align: 'center' });
    else document.getElementById(`segment-${id}`)?.scrollIntoView({ block: 'center' });
    setMarkedId(id);
  }, [shownId, shownTimes, segments, isVisible, virtualizer]);

  useEffect(() => {
    if (!markedId) return;
    const timer = setTimeout(() => setMarkedId(null), MARKED_MS);
    return () => clearTimeout(timer);
  }, [markedId]);

  /** Also called for the scrolling of the page itself, which comes when nothing is waited for */
  const onScroll = useCallback(() => { waitingRef.current = null; }, []);

  return { markedId, onScroll };
}
