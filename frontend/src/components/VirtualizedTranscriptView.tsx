'use client';

import React, { useRef, useReducer, startTransition, useEffect, memo } from "react";
import { measureElement, useVirtualizer } from "@tanstack/react-virtual";
import { useAutoScroll } from "@/hooks/useAutoScroll";
import { useShownLine } from "@/hooks/useShownLine";
import { useTranscriptStreaming } from "@/hooks/useTranscriptStreaming";
import { ConfidenceIndicator } from "./ConfidenceIndicator";
import { Tooltip, TooltipContent, TooltipTrigger } from "./ui/tooltip";
import { Button } from "./ui/button";
import { motion } from "framer-motion";
import { Loader2 } from "lucide-react";
import { TranscriptSegmentData } from "@/types";
import { type MeetingSpeaker, speakerColor, speakerName } from "@/lib/speakers";
import { formatDuration } from "@/lib/time";
import { cn } from "@/lib/utils";

export interface VirtualizedTranscriptViewProps {
    /** Transcript segments to display */
    segments: TranscriptSegmentData[];
    /** Names of the speakers that segments refer to */
    speakers?: MeetingSpeaker[];
    /** Whether recording is in progress */
    isRecording?: boolean;
    /** Whether recording is paused */
    isPaused?: boolean;
    /** Whether processing/finalizing transcription */
    isProcessing?: boolean;
    /** Whether stopping */
    isStopping?: boolean;
    /** Enable streaming effect for latest segment */
    enableStreaming?: boolean;
    /** Show confidence indicators */
    showConfidence?: boolean;
    /** Completely disable auto-scroll behavior (for meeting details page) */
    disableAutoScroll?: boolean;
    /** Shown without segments while nothing is recorded */
    emptyState?: React.ReactNode;

    // Pagination props (infinite scroll)
    hasMore?: boolean;
    isLoadingMore?: boolean;
    /** The next page could not be read: it is not requested again by itself */
    loadMoreFailed?: boolean;
    totalCount?: number;
    loadedCount?: number;
    onLoadMore?: () => void;

    /** The line of the recording that is played */
    heardId?: string | null;
    /** The line to go to when it is loaded. It is marked for a moment, like the one that is played */
    shownId?: string | null;
    /** Another number for going there again */
    shownTimes?: number;
    /** The times play the recording from there */
    onPlayFrom?: (second: number) => void;
}

// Threshold for enabling virtualization (below this, use simple rendering)
const VIRTUALIZATION_THRESHOLD = 10;
const ESTIMATED_ROW_HEIGHT = 60;

// Helper function to remove filler words and repetitions
function cleanStopWords(text: string): string {
    const stopWords = ['uh', 'um', 'er', 'ah', 'hmm', 'hm', 'eh', 'oh'];

    let cleanedText = text;
    stopWords.forEach(word => {
        const pattern = new RegExp(`\\b${word}\\b[,\\s]*`, 'gi');
        cleanedText = cleanedText.replace(pattern, ' ');
    });

    return cleanedText.replace(/\s+/g, ' ').trim();
}

/** The name and color of the speaker where the speaker changes. */
function speakerProps(segments: TranscriptSegmentData[], index: number, speakers: MeetingSpeaker[]) {
    const { speaker } = segments[index];
    const previous = segments[index - 1]?.speaker;
    if ((speaker ?? null) === (previous ?? null)) return {};
    return speaker
        ? { speakerLabel: speakerName(speaker, speakers), color: speakerColor(speaker) }
        // Otherwise the line would look like one of the speaker before it
        : { speakerLabel: 'Unknown speaker' };
}

const NO_SPEAKERS: MeetingSpeaker[] = [];

const WELCOME = (
    <>
        <p className="text-lg font-semibold text-ink">Welcome to Tandem!</p>
        <p className="mt-1 text-xs">Start recording to see live transcription</p>
    </>
);

function SegmentTime({ timestamp, confidence, isMarked, onPlayFrom }: { timestamp: number; confidence?: number; isMarked: boolean; onPlayFrom?: (second: number) => void }) {
    const className = cn("shrink-0 rounded-sm text-xs tabular-nums", isMarked ? "text-ink" : "text-ink-muted");
    if (confidence === undefined && !onPlayFrom) return <span className={className}>{formatDuration(timestamp)}</span>;
    // Not a stop for Tab: there is one in every line, before the buttons of the recorder or the player
    const button = {
        tabIndex: -1,
        className: cn(className, "hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"),
        ...(onPlayFrom && { "aria-label": `Play from ${formatDuration(timestamp)}`, onClick: () => onPlayFrom(timestamp) }),
    };
    if (confidence === undefined) return <button type="button" title="Play from here" {...button}>{formatDuration(timestamp)}</button>;
    return (
        <Tooltip>
            <TooltipTrigger {...button}>
                {formatDuration(timestamp)}
            </TooltipTrigger>
            <TooltipContent><ConfidenceIndicator confidence={confidence} /></TooltipContent>
        </Tooltip>
    );
}

/** A thin line at the edge of the row that is played, or that the page has just gone to */
const MARK = "relative before:absolute before:bottom-0 before:-left-2.5 before:w-0.5 before:rounded-full before:bg-ink-muted";

// Memoized transcript segment component
const TranscriptSegment = memo(function TranscriptSegment({
    id,
    timestamp,
    hasNoTime,
    text,
    confidence,
    speakerLabel,
    color,
    isMarked,
    onPlayFrom,
}: {
    id: string;
    timestamp: number;
    hasNoTime?: boolean;
    text: string;
    confidence?: number;
    /** Set on the first segment of a speaker's remark */
    speakerLabel?: string;
    color?: string;
    isMarked: boolean;
    onPlayFrom?: (second: number) => void;
}) {
    const displayText = cleanStopWords(text) || text.trim();
    const time = !hasNoTime && <SegmentTime timestamp={timestamp} confidence={confidence} isMarked={isMarked} onPlayFrom={onPlayFrom} />;

    return (
        // Padding, because the list measures the row without its margin
        <div id={`segment-${id}`} aria-current={isMarked || undefined} className={cn(speakerLabel ? "pt-4" : "pt-2", isMarked && MARK, isMarked && (speakerLabel ? "before:top-4" : "before:top-2"))}>
            {speakerLabel ? (
                <div className="mb-0.5 flex items-baseline justify-between gap-3">
                    <p title={speakerLabel} className="truncate text-xs font-semibold text-ink-muted" style={{ color }}>{speakerLabel}</p>
                    {time}
                </div>
            ) : (
                <div className="float-right pl-3 leading-[18px]">{time}</div>
            )}
            <p className="selectable break-words text-sm">
                {/* Not on the paragraph: it would lie over the time */}
                {displayText ? <span className={cn("transition-opacity duration-150 ease-out", !isMarked && "opacity-80")}>{displayText}</span> : <span className="text-ink-muted">Silence</span>}
            </p>
        </div>
    );
});

export const VirtualizedTranscriptView: React.FC<VirtualizedTranscriptViewProps> = ({
    segments,
    speakers = NO_SPEAKERS,
    isRecording = false,
    isPaused = false,
    isProcessing = false,
    isStopping = false,
    enableStreaming = false,
    showConfidence = true,
    disableAutoScroll = false,
    emptyState = WELCOME,
    hasMore = false,
    isLoadingMore = false,
    loadMoreFailed = false,
    totalCount = 0,
    loadedCount = 0,
    onLoadMore,
    heardId = null,
    shownId = null,
    shownTimes = 0,
    onPlayFrom,
}) => {
    // Create scroll ref first - shared between virtualizer and auto-scroll hook
    const scrollRef = useRef<HTMLDivElement>(null);
    // Ref for infinite scroll trigger element
    const loadMoreTriggerRef = useRef<HTMLDivElement>(null);

    // Force re-render without flushSync (avoids React warning)
    const [, rerender] = useReducer((x: number) => x + 1, 0);

    // Setup virtualizer for efficient rendering of large lists
    const virtualizer = useVirtualizer({
        count: segments.length,
        getScrollElement: () => scrollRef.current,
        estimateSize: () => ESTIMATED_ROW_HEIGHT,
        // While a narrow page shows something else instead, the rows have no height: the known one stays, and with it the place in the text
        measureElement: (row, entry, instance) => (
            measureElement(row, entry, instance)
            || instance.measurementsCache[instance.indexFromElement(row)]?.size
            || ESTIMATED_ROW_HEIGHT
        ),
        overscan: 10, // Render extra items above/below viewport
        onChange: () => {
            startTransition(() => {
                rerender();
            });
        },
    });

    // Custom hook for auto-scrolling (supports both virtualized and non-virtualized)
    useAutoScroll({
        scrollRef,
        segments,
        isRecording,
        isPaused,
        virtualizer,
        virtualizationThreshold: VIRTUALIZATION_THRESHOLD,
        disableAutoScroll,
    });

    // Streaming text effect hook (typewriter animation for new transcripts)
    const { getDisplayText } = useTranscriptStreaming(
        segments,
        isRecording,
        enableStreaming
    );

    // Infinite scroll: IntersectionObserver to trigger loading more
    useEffect(() => {
        if (!onLoadMore || !hasMore || isLoadingMore || loadMoreFailed || isRecording || segments.length === 0) {
            return;
        }

        const triggerElement = loadMoreTriggerRef.current;
        if (!triggerElement) return;

        const observer = new IntersectionObserver(
            (entries) => {
                if (entries[0].isIntersecting && hasMore && !isLoadingMore) {
                    onLoadMore();
                }
            },
            {
                root: null,
                rootMargin: '100px',
                threshold: 0,
            }
        );

        observer.observe(triggerElement);

        return () => observer.disconnect();
    }, [hasMore, isLoadingMore, loadMoreFailed, onLoadMore, isRecording, segments.length]);

    // Scroll-based fallback for fast scrolling
    useEffect(() => {
        if (!onLoadMore || !hasMore || isLoadingMore || loadMoreFailed || isRecording) return;

        const scrollElement = scrollRef.current;
        if (!scrollElement) return;

        let ticking = false;

        const handleScroll = () => {
            if (ticking || isLoadingMore || !hasMore) return;

            ticking = true;
            requestAnimationFrame(() => {
                const { scrollTop, scrollHeight, clientHeight } = scrollElement;
                const scrollBottom = scrollHeight - scrollTop - clientHeight;

                // Trigger load when within 200px of bottom
                if (scrollBottom < 200 && hasMore && !isLoadingMore) {
                    onLoadMore();
                }
                ticking = false;
            });
        };

        scrollElement.addEventListener('scroll', handleScroll, { passive: true });
        return () => scrollElement.removeEventListener('scroll', handleScroll);
    }, [onLoadMore, hasMore, isLoadingMore, loadMoreFailed, isRecording]);

    // Use simple rendering for small lists, virtualization for large lists
    const useVirtualization = segments.length >= VIRTUALIZATION_THRESHOLD;

    const { markedId, onScroll } = useShownLine({
        shownId,
        shownTimes,
        segments,
        // It measures a short list too, and draws this again when the list gets a height or loses it
        isVisible: Boolean(virtualizer.scrollRect?.height),
        virtualizer: useVirtualization ? virtualizer : undefined,
    });

    const renderSegment = (segment: TranscriptSegmentData, index: number) => (
        <TranscriptSegment
            id={segment.id}
            timestamp={segment.timestamp}
            hasNoTime={segment.hasNoTime}
            text={getDisplayText(segment)}
            confidence={showConfidence ? segment.confidence : undefined}
            isMarked={segment.id === heardId || segment.id === markedId}
            onPlayFrom={onPlayFrom}
            {...speakerProps(segments, index, speakers)}
        />
    );

    return (
        <div ref={scrollRef} onScroll={onScroll} className="flex h-full flex-col overflow-y-auto px-[var(--transcript-side,20px)] pb-[calc(16px+var(--player,0px))] pt-2">
            {segments.length === 0 ? (
                <div className="my-auto py-8 text-center text-ink-muted">
                    {isRecording ? (
                        <>
                            <span
                                className={cn(
                                    "mx-auto mb-3 block size-2.5 rounded-full",
                                    isPaused ? "bg-warn-ink" : "animate-pulse bg-brand-bright",
                                )}
                            />
                            <p className="text-sm font-medium text-ink">
                                {isPaused ? 'Recording paused' : 'Listening for speech...'}
                            </p>
                            <p className="mt-1 text-xs">
                                {isPaused ? 'Click resume to continue recording' : 'Speak to see live transcription'}
                            </p>
                        </>
                    ) : emptyState}
                </div>
            ) : useVirtualization ? (
                // Virtualized rendering for large lists
                <div className="relative w-full shrink-0" style={{ height: virtualizer.getTotalSize() }}>
                    {virtualizer.getVirtualItems().map((virtualRow) => (
                        <div
                            key={segments[virtualRow.index].id}
                            data-index={virtualRow.index}
                            ref={virtualizer.measureElement}
                            className="absolute left-0 top-0 w-full"
                            style={{ transform: `translateY(${virtualRow.start}px)` }}
                        >
                            {renderSegment(segments[virtualRow.index], virtualRow.index)}
                        </div>
                    ))}
                </div>
            ) : (
                // Simple rendering for small lists: new lines appear smoothly
                segments.map((segment, index) => (
                    <motion.div
                        key={segment.id}
                        initial={isRecording ? { opacity: 0, y: 5 } : false}
                        animate={{ opacity: 1, y: 0 }}
                        transition={{ duration: 0.15 }}
                    >
                        {renderSegment(segment, index)}
                    </motion.div>
                ))
            )}

            {/* Infinite scroll trigger and loading indicator */}
            {(hasMore || isLoadingMore) && !isRecording && segments.length > 0 && (
                <div ref={loadMoreTriggerRef} className="flex items-center justify-center gap-2 pt-6 text-xs text-ink-muted">
                    {isLoadingMore ? (
                        <><Loader2 className="size-3.5 animate-spin" /> Loading more...</>
                    ) : loadMoreFailed ? (
                        <>
                            Could not load the rest
                            <Button variant="secondary" size="sm" onClick={onLoadMore}>Try again</Button>
                        </>
                    ) : totalCount > 0 && (
                        <span className="tabular-nums">Showing {loadedCount} of {totalCount} segments</span>
                    )}
                </div>
            )}

            {/* Listening indicator when recording */}
            {!isStopping && isRecording && !isPaused && !isProcessing && segments.length > 0 && (
                <p className="flex items-center gap-2 pt-4 text-xs text-ink-muted">
                    <span className="size-2 animate-pulse rounded-full bg-brand-bright" /> Listening...
                </p>
            )}
        </div>
    );
};
