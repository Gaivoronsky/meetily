import React, { memo, useLayoutEffect, useRef, useState } from 'react';
import { Loader2, Pause, Play } from 'lucide-react';
import { Button } from '@/components/ui/button';
import type { Player } from '@/hooks/usePlayer';
import { formatDuration } from '@/lib/time';
import { cn } from '@/lib/utils';

/** From one line of a wave to the next, in px */
const PITCH = 3;
/** Of the arrow keys, and of Page Up and Page Down */
const [STEP, LEAP] = [5, 30];

const LOOKS = {
  /** In a card, over its whole width */
  box: { bar: 'rounded-lg bg-card pl-[11px] pr-3.5', wave: 'flex-1', line: 1, loud: 18, quiet: 4 },
  /** Floats over a page */
  pill: { bar: 'rounded-full border border-line-strong bg-popover pl-2.5 pr-1.5 shadow-float', wave: 'w-[168px]', line: 2, loud: 26, quiet: 3 },
};
type Look = keyof typeof LOOKS;

/** The loudest value of each part. There can be more parts than values. */
export function fit(values: number[], parts: number): number[] {
  return Array.from({ length: parts }, (_, part) => {
    const from = Math.floor(part * values.length / parts);
    return Math.max(0, ...values.slice(from, Math.max(from + 1, Math.floor((part + 1) * values.length / parts))));
  });
}

/** There can be 200 of them, and the place moves 60 times a second */
const Lines = memo(function Lines({ peaks, count, look, className }: { peaks: number[]; count: number; look: Look; className: string }) {
  const { line, loud, quiet } = LOOKS[look];
  return (
    <div className={cn('flex h-full items-center', className)} style={{ gap: PITCH - line }}>
      {fit(peaks, count).map((peak, index) => (
        <span
          key={index} className="shrink-0 rounded-full bg-current transition-[height] duration-200 ease-out"
          style={{ width: line, height: Math.max(quiet, Math.round(peak * loud)) }}
        />
      ))}
    </div>
  );
});

const NO_PEAKS: number[] = [];

interface WaveProps {
  /** How loud each part is, 0 to 1. Null until it is known: then the lines are short */
  peaks: number[] | null;
  seconds: number;
  position: number;
  look: Look;
  onSeek: (second: number) => void;
}

/** A click or a drag goes to a place in the sound, and so do the arrow keys. */
export function Wave({ peaks, seconds, position, look, onSeek }: WaveProps) {
  const box = useRef<HTMLDivElement>(null);
  const isDragged = useRef(false);
  const [count, setCount] = useState(0);
  useLayoutEffect(() => {
    const element = box.current;
    if (!element) return;
    const measure = () => setCount(Math.floor((element.clientWidth + PITCH - LOOKS[look].line) / PITCH));
    measure();
    const sizes = new ResizeObserver(measure);
    sizes.observe(element);
    return () => sizes.disconnect();
  }, [look]);

  const place = seconds > 0 ? Math.min(1, position / seconds) * 100 : 0;
  const seek = (event: React.PointerEvent<HTMLDivElement>) => {
    const { left, width } = event.currentTarget.getBoundingClientRect();
    onSeek(Math.min(1, Math.max(0, (event.clientX - left) / width)) * seconds);
  };
  const onKeyDown = (event: React.KeyboardEvent) => {
    const next = {
      ArrowLeft: position - STEP, ArrowDown: position - STEP, ArrowRight: position + STEP, ArrowUp: position + STEP,
      PageDown: position - LEAP, PageUp: position + LEAP, Home: 0, End: seconds,
    }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    onSeek(Math.min(seconds, Math.max(0, next)));
  };
  return (
    <div
      ref={box} role="slider" tabIndex={0} aria-label="Place in the sound"
      aria-valuemin={0} aria-valuemax={Math.round(seconds)} aria-valuenow={Math.round(position)}
      aria-valuetext={`${formatDuration(position)} of ${formatDuration(seconds)}`}
      onKeyDown={onKeyDown}
      onPointerDown={(event) => { if (event.button !== 0) return; isDragged.current = true; event.currentTarget.setPointerCapture(event.pointerId); seek(event); }}
      onPointerMove={(event) => { if (isDragged.current) seek(event); }}
      onPointerUp={() => { isDragged.current = false; }}
      onPointerCancel={() => { isDragged.current = false; }}
      className={cn('relative h-8 min-w-0 touch-none rounded-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', LOOKS[look].wave)}
    >
      <Lines peaks={peaks ?? NO_PEAKS} count={count} look={look} className="text-ink-faint" />
      <div aria-hidden="true" className="absolute inset-0" style={{ clipPath: `inset(0 ${100 - place}% 0 0)` }}>
        <Lines peaks={peaks ?? NO_PEAKS} count={count} look={look} className="text-ink" />
      </div>
      {look === 'pill' && <span aria-hidden="true" className="absolute top-1/2 h-[18px] w-0.5 -translate-y-1/2 rounded-full bg-ink" style={{ left: `calc((100% - 2px) * ${place / 100})` }} />}
    </div>
  );
}

interface SoundBarProps {
  player: Player;
  peaks: number[] | null;
  look: Look;
  /** While nothing is known about the sound */
  isDisabled?: boolean;
  className?: string;
  /** After the time */
  children?: React.ReactNode;
}

/** The one player of the app: a button, the wave and the time. Before it plays, the time is the length. */
export function SoundBar({ player, peaks, look, isDisabled = false, className, children }: SoundBarProps) {
  const { seconds, position, isLoading, isPlaying, toggle, seek, audio } = player;
  const length = formatDuration(seconds);
  return (
    <div className={cn('flex h-[46px] items-center gap-2', LOOKS[look].bar, className)}>
      {/* Not disabled while it is loaded, or the keyboard would lose it */}
      <Button variant="ghost" size="icon" disabled={isDisabled} aria-busy={isLoading} onClick={toggle} title={isPlaying ? 'Pause' : 'Play'} aria-label={isPlaying ? 'Pause' : 'Play'} className="shrink-0">
        {isLoading ? <Loader2 className="animate-spin" /> : isPlaying ? <Pause fill="currentColor" /> : <Play fill="currentColor" />}
      </Button>
      <Wave peaks={peaks} seconds={seconds} position={position} look={look} onSeek={seek} />
      {/* As wide as the length, so that nothing moves */}
      <span className="shrink-0 text-right text-ctl tabular-nums text-ink-soft" style={{ minWidth: `${length.length}ch` }}>
        {isPlaying || position > 0 ? formatDuration(position) : length}
      </span>
      {children}
      <audio {...audio} />
    </div>
  );
}
