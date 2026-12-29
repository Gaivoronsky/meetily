import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { SoundBar } from '@/components/shared/SoundBar';
import { usePlayer } from '@/hooks/usePlayer';

/** More than the wave has lines in the widest card */
const PEAKS = 400;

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

/** The sound of a dictation */
export function Player({ id, seconds, from, isOpen, onPosition }: PlayerProps) {
  const [peaks, setPeaks] = useState<number[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let isCurrent = true;
    invoke<number[]>('get_dictation_peaks', { id, bars: PEAKS })
      .then((next) => { if (isCurrent) setPeaks(next); })
      .catch((reason) => { if (isCurrent) setError(String(reason)); });
    return () => { isCurrent = false; };
  }, [id]);

  const load = async () => {
    // Where Tauri cannot send bytes, it sends them as a list of numbers
    const sent = await invoke<ArrayBuffer | number[]>('get_dictation_audio', { id });
    return URL.createObjectURL(new Blob([sent instanceof ArrayBuffer ? sent : new Uint8Array(sent)], { type: 'audio/wav' }));
  };
  const player = usePlayer({ load, seconds, from, isOpen, onPosition });

  const problem = error ?? player.error;
  if (problem) return <p className="text-ctl text-ink-muted">{problem}</p>;
  return <SoundBar player={player} peaks={peaks} look="box" isDisabled={!peaks} />;
}
