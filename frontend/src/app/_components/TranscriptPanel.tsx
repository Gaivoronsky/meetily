import { type RefObject, useEffect, useMemo, useRef } from 'react';
import { VirtualizedTranscriptView } from '@/components/VirtualizedTranscriptView';
import { useRecordingState } from '@/contexts/RecordingStateContext';
import { useTranscripts } from '@/contexts/TranscriptContext';
import { LIVE_SPEAKERS, liveSpeakers } from '@/lib/speakers';
import { cn } from '@/lib/utils';

/**
 * Keeps the end in view while text is added and typed, until the user scrolls up.
 * The element scrolls its first child.
 */
function useFollowEnd(ref: RefObject<HTMLElement>, isOn: boolean) {
  useEffect(() => {
    const scroller = ref.current?.firstElementChild;
    if (!scroller || !isOn) return;

    let isAtEnd = true;
    let lastTop = 0;
    let lastInput = 0;
    // The list moves the position up too, when its rows are lower than it expected, so only input counts
    const isUser = () => Date.now() - lastInput < 1000;
    const onInput = ({ type }: Event) => { lastInput = type === 'pointerdown' ? Infinity : Date.now(); };
    const look = () => {
      const { scrollTop, scrollHeight, clientHeight } = scroller;
      const rest = scrollHeight - scrollTop - clientHeight;
      if (scrollTop < lastTop && isUser()) {
        isAtEnd = rest < 2;
        // A scroll that goes on after the last input: momentum, or a drag of the scroll bar
        lastInput = Math.max(lastInput, Date.now());
      } else if (scrollTop > lastTop && rest < 40) {
        isAtEnd = true;
      }
      lastTop = scrollTop;
    };
    const follow = () => {
      // The user may have scrolled since the last event
      look();
      if (!isAtEnd) return;
      scroller.scrollTop = scroller.scrollHeight;
      lastTop = scroller.scrollTop;
    };

    const listeners = new AbortController();
    const options = { passive: true, signal: listeners.signal };
    scroller.addEventListener('scroll', look, options);
    for (const type of ['wheel', 'touchmove', 'keydown', 'pointerdown']) scroller.addEventListener(type, onInput, options);
    window.addEventListener('pointerup', onInput, options);
    // Sizes, not changes of the text: a new height can take effect a frame after the change
    const sizes = new ResizeObserver(follow);
    const watch = () => { for (const element of [scroller, ...scroller.children]) sizes.observe(element); };
    const additions = new MutationObserver(watch);
    additions.observe(scroller, { childList: true });
    watch();
    return () => {
      listeners.abort();
      additions.disconnect();
      sizes.disconnect();
    };
  }, [ref, isOn]);
}

interface TranscriptPanelProps {
  isProcessing: boolean;
  isStopping: boolean;
  /** A recording that goes on or has just ended: its newest text stays in view */
  isLive: boolean;
}

/** The transcript in memory. It scrolls inside, so the parent decides the height. */
export function TranscriptPanel({ isProcessing, isStopping, isLive }: TranscriptPanelProps) {
  const { transcripts, liveVoices } = useTranscripts();
  const { isRecording, isPaused } = useRecordingState();
  const panelRef = useRef<HTMLDivElement>(null);
  const hasView = isRecording || transcripts.length > 0;
  useFollowEnd(panelRef, isLive && hasView);

  // Convert transcripts to segments for virtualized view
  const segments = useMemo(() => {
    const speakers = liveSpeakers(transcripts, liveVoices);
    return transcripts.map((t, index) => ({
      id: t.id,
      timestamp: t.audio_start_time ?? 0,
      endTime: t.audio_end_time,
      text: t.text,
      confidence: t.confidence,
      speaker: speakers[index],
    }));
  }, [transcripts, liveVoices]);

  return (
    <div
      ref={panelRef}
      className={cn('selectable h-full [&>div]:overflow-y-scroll', isLive
        // As wide as the page, so that the scroll bar is at the edge. The text is a column of 720 px, as on the other pages
        ? '[&>div]:px-[max(20px,calc(50%-365px))] [&>div]:py-5'
        : '[&>div]:px-4 [&>div]:pb-4 [&>div]:pt-1')}
    >
      {hasView && (
        <VirtualizedTranscriptView
          segments={segments}
          speakers={LIVE_SPEAKERS}
          isRecording={isRecording}
          isPaused={isPaused}
          isProcessing={isProcessing}
          isStopping={isStopping}
          enableStreaming={isRecording && !window.matchMedia?.('(prefers-reduced-motion: reduce)').matches}
          // The backend makes the number up: from the length of the text for Whisper, 0.85 for the other engines
          showConfidence={false}
        />
      )}
    </div>
  );
}
