import { useEffect, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';

/** What is heard, or will be when it is loaded. In the whole app there is only one. */
let heard: HTMLAudioElement | null = null;

function beQuiet() {
  const last = heard;
  heard = null;
  last?.pause();
}

function stop(element: HTMLAudioElement | null) {
  if (heard === element) beQuiet();
}

function forget(address: string | null) {
  if (address?.startsWith('blob:')) URL.revokeObjectURL(address);
}

/** For `load`, of a WAV from Rust. Where Tauri cannot send bytes, it sends them as a list of numbers */
export const wavAddress = (sent: ArrayBuffer | number[]) => (
  URL.createObjectURL(new Blob([sent instanceof ArrayBuffer ? sent : new Uint8Array(sent)], { type: 'audio/wav' }))
);

interface PlayerOptions {
  /** Gives the address of the sound. Asked only when it is played for the first time. */
  load: () => Promise<string>;
  /** The length of the sound */
  seconds: number;
  /** A new object plays from this second */
  from?: { second: number } | null;
  /** False makes it quiet at once, also if it is still being loaded */
  isOpen?: boolean;
  speed?: number;
  /** Called many times a second while it plays, after a jump, and with null at the end */
  onPosition?: (second: number | null) => void;
}

/** Plays one sound in an `<audio {...audio} />`. Another sound, a recording, a dictation or the end of the page stops it. */
export function usePlayer({ load, seconds, from = null, isOpen = true, speed = 1, onPosition }: PlayerOptions) {
  const [error, setError] = useState<string | null>(null);
  const [isLoading, setIsLoading] = useState(false);
  const [isPlaying, setIsPlaying] = useState(false);
  const [position, setPosition] = useState(0);
  const ref = useRef<HTMLAudioElement>(null);
  const address = useRef<string | null>(null);
  /** Done when the element knows the sound */
  const opening = useRef<Promise<void> | null>(null);
  /** Where it begins when it is loaded */
  const start = useRef(0);
  const tell = useRef(onPosition);
  tell.current = onPosition;

  useEffect(() => { if (!isOpen) stop(ref.current); }, [isOpen]);
  useEffect(() => {
    // Its sound would be recorded with the sound of the Mac
    const listening = [
      listen('recording-starting', beQuiet),
      listen('dictation-starting', beQuiet),
      listen<{ listening: unknown }>('live-dictation', ({ payload }) => { if (payload.listening) beQuiet(); }),
    ];
    const element = ref.current;
    return () => {
      listening.forEach((one) => { void one.then((end) => end()); });
      stop(element);
      if (!address.current) return;
      // Otherwise a long recording stays in the memory for a while
      element?.removeAttribute('src');
      element?.load();
      forget(address.current);
      [address.current, opening.current] = [null, null];
    };
  }, []);

  useEffect(() => {
    // A sound that is loaded begins with the default one
    if (ref.current) ref.current.defaultPlaybackRate = ref.current.playbackRate = speed;
  }, [speed]);

  const follow = () => {
    const now = ref.current?.currentTime ?? 0;
    setPosition(now);
    tell.current?.(now);
  };
  // Smoother than the four events a second of the element
  useEffect(() => {
    if (!isPlaying) return;
    let frame = requestAnimationFrame(function next() {
      follow();
      frame = requestAnimationFrame(next);
    });
    return () => cancelAnimationFrame(frame);
  }, [isPlaying]);

  const open = async (element: HTMLAudioElement) => {
    setIsLoading(true);
    try {
      const found = await load();
      // The page is gone
      if (ref.current !== element) return forget(found);
      address.current = found;
      element.src = found;
      await new Promise((done, fail) => {
        element.onloadedmetadata = done;
        element.onerror = () => fail(element.error);
      });
      element.currentTime = start.current;
    } finally {
      setIsLoading(false);
    }
  };

  const play = async (second?: number) => {
    const element = ref.current;
    if (!element) return;
    if (heard !== element) beQuiet();
    heard = element;
    if (second !== undefined) start.current = second;
    try {
      await (opening.current ??= open(element));
      // Something else has begun meanwhile, or the card is closed
      if (heard !== element) return;
      if (second !== undefined) element.currentTime = start.current;
      await element.play();
    } catch (reason) {
      // A pause right after the start
      if (reason instanceof Error && reason.name === 'AbortError') return;
      stop(element);
      console.error('Failed to play a sound:', reason);
      setError('This sound cannot be played.');
    }
  };
  const playRef = useRef(play);
  playRef.current = play;
  useEffect(() => { if (from) void playRef.current(from.second); }, [from]);

  return {
    error, isLoading, isPlaying, position, seconds,
    /** While it is loaded, a second press takes the first one back */
    toggle: () => { if (heard === ref.current) beQuiet(); else void play(); },
    seek: (second: number) => {
      const next = Math.min(seconds, Math.max(0, second));
      start.current = next;
      if (ref.current && address.current) ref.current.currentTime = next;
      setPosition(next);
      onPosition?.(next);
    },
    audio: {
      ref,
      onPlay: () => {
        // Also by a key of the keyboard for music
        if (heard !== ref.current) beQuiet();
        heard = ref.current;
        setIsPlaying(true);
      },
      onPause: () => {
        // Not if it plays again by now: the event comes a little later
        if (ref.current?.paused) stop(ref.current);
        setIsPlaying(false);
        // There are no frames while other windows cover this one
        follow();
      },
      onEnded: () => {
        if (heard === ref.current) heard = null;
        setIsPlaying(false);
        setPosition(0);
        tell.current?.(null);
      },
    },
  };
}

export type Player = ReturnType<typeof usePlayer>;
