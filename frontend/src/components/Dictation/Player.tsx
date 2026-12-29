import React, { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Loader2, Pause, Play } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { formatDuration } from '@/lib/time';

const BARS = 90;
const SILENCE = Array<number>(BARS).fill(0);

interface PlayerProps {
  id: string;
  seconds: number;
  /** A new object plays from this second */
  from?: { second: number } | null;
  /** False while its card closes: then it is quiet at once */
  isOpen?: boolean;
  /** Called many times a second while it plays, after a click on the wave, and with null at the end */
  onPosition?: (second: number | null) => void;
}

/** The sound of a dictation: its wave fills while it plays. A click on the wave goes there. */
export function Player({ id, seconds, from = null, isOpen = true, onPosition }: PlayerProps) {
  const [peaks, setPeaks] = useState<number[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [isLoading, setIsLoading] = useState(false);
  const [isPlaying, setIsPlaying] = useState(false);
  const [position, setPosition] = useState(0);
  const audio = useRef<HTMLAudioElement>(null);
  const url = useRef<string | null>(null);
  const tell = useRef(onPosition);
  tell.current = onPosition;
  const isHeard = useRef(isOpen);
  isHeard.current = isOpen;
  useEffect(() => { if (!isOpen) audio.current?.pause(); }, [isOpen]);

  useEffect(() => {
    let isCurrent = true;
    invoke<number[]>('get_dictation_peaks', { id, bars: BARS })
      .then((next) => { if (isCurrent) setPeaks(next); })
      .catch((reason) => { if (isCurrent) setError(String(reason)); });
    return () => {
      isCurrent = false;
      if (url.current) URL.revokeObjectURL(url.current);
      url.current = null;
    };
  }, [id]);

  // Smoother than the four events a second of the element
  useEffect(() => {
    if (!isPlaying) return;
    let frame = requestAnimationFrame(function follow() {
      const now = audio.current?.currentTime ?? 0;
      setPosition(now);
      tell.current?.(now);
      frame = requestAnimationFrame(follow);
    });
    return () => cancelAnimationFrame(frame);
  }, [isPlaying]);

  /** Only when it is wanted: a long sound takes a moment */
  const load = async (element: HTMLAudioElement) => {
    setIsLoading(true);
    try {
      // Where Tauri cannot send bytes, it sends them as a list of numbers
      const sent = await invoke<ArrayBuffer | number[]>('get_dictation_audio', { id });
      if (audio.current !== element) return;
      url.current = URL.createObjectURL(new Blob([sent instanceof ArrayBuffer ? sent : new Uint8Array(sent)], { type: 'audio/wav' }));
      element.src = url.current;
      await new Promise((done, fail) => {
        element.onloadedmetadata = done;
        element.onerror = () => fail(element.error);
      });
      element.currentTime = position;
    } finally {
      setIsLoading(false);
    }
  };

  const play = async (second?: number) => {
    const element = audio.current;
    if (!element) return;
    try {
      if (!url.current) await load(element);
      // The card may be closed by now
      if (audio.current !== element || !isHeard.current) return;
      if (second !== undefined) element.currentTime = second;
      await element.play();
    } catch (reason) {
      // A pause right after the start
      if (reason instanceof Error && reason.name === 'AbortError') return;
      console.error('Failed to play a dictation:', reason);
      setError('This sound cannot be played.');
    }
  };
  const toggle = () => { if (isPlaying) audio.current?.pause(); else void play(); };
  const playRef = useRef(play);
  playRef.current = play;
  useEffect(() => { if (from) void playRef.current(from.second); }, [from]);
  const jump = (event: React.MouseEvent<HTMLDivElement>) => {
    const box = event.currentTarget.getBoundingClientRect();
    const next = Math.min(1, Math.max(0, (event.clientX - box.left) / box.width)) * seconds;
    if (audio.current && url.current) audio.current.currentTime = next;
    setPosition(next);
    onPosition?.(next);
  };

  if (error) return <p className="text-ctl text-ink-muted">{error}</p>;
  return (
    <div className="flex h-9 items-center gap-2.5">
      <Button variant="ghost" size="icon" disabled={!peaks || isLoading} onClick={toggle} title={isPlaying ? 'Pause' : 'Play'}>
        {isLoading ? <Loader2 className="animate-spin" /> : isPlaying ? <Pause /> : <Play />}
      </Button>
      <div aria-hidden="true" className="flex h-7 flex-1 items-center gap-[2px]" onClick={jump}>
        {(peaks ?? SILENCE).map((peak, index) => (
          <span
            key={index}
            className={`flex-1 rounded-full transition-[height] duration-300 ease-out ${(index + 0.5) / BARS * seconds < position ? 'bg-ink' : 'bg-ink-faint'}`}
            style={{ height: Math.max(2, peak * 26) }}
          />
        ))}
      </div>
      <span className="text-ctl tabular-nums text-ink-muted">{formatDuration(isPlaying || position > 0 ? position : seconds)}</span>
      <audio
        ref={audio} onPlay={() => setIsPlaying(true)} onPause={() => setIsPlaying(false)}
        onEnded={() => { setIsPlaying(false); setPosition(0); tell.current?.(null); }}
      />
    </div>
  );
}
