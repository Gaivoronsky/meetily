import React, { useState } from 'react';
import { convertFileSrc } from '@tauri-apps/api/core';
import { SoundBar } from '@/components/shared/SoundBar';
import { Button } from '@/components/ui/button';
import type { MeetingSound } from '@/hooks/meeting-details/useMeetingSound';
import { usePlayer } from '@/hooks/usePlayer';

const SPEED_KEY = 'tandem.meetingDetails.playerSpeed';
const SPEEDS = [1, 1.25, 1.5, 2];

function readStoredSpeed(): number {
  const speed = Number(localStorage.getItem(SPEED_KEY));
  return SPEEDS.includes(speed) ? speed : 1;
}

interface MeetingPlayerProps {
  meetingId: string;
  sound: MeetingSound;
  /** A new object plays from this second */
  from: { second: number } | null;
  /** The page can be seen. Otherwise nobody could stop it */
  isOpen?: boolean;
  /** Called many times a second while it plays, after a jump, and with null at the end */
  onPosition: (second: number | null) => void;
}

/** The recording of a meeting. It floats over the lower end of the page, which leaves room for it with `--player`. */
export function MeetingPlayer({ meetingId, sound: { seconds, peaks }, from, isOpen, onPosition }: MeetingPlayerProps) {
  const [speed, setSpeed] = useState(readStoredSpeed);
  // The bytes come from src-tauri/src/audio/player.rs, some at a time
  const player = usePlayer({ load: async () => convertFileSrc(meetingId, 'recording'), seconds, from, isOpen, speed, onPosition });
  const changeSpeed = () => {
    const next = SPEEDS[(SPEEDS.indexOf(speed) + 1) % SPEEDS.length];
    localStorage.setItem(SPEED_KEY, String(next));
    setSpeed(next);
  };
  return (
    <div className="pointer-events-none absolute inset-x-0 bottom-4 z-20 flex justify-center duration-200 ease-out animate-in fade-in slide-in-from-bottom-2">
      {player.error ? (
        <p className="pointer-events-auto rounded-full border border-line-strong bg-popover px-4 py-2 text-ctl text-ink-muted shadow-float">This recording cannot be played here</p>
      ) : (
        <SoundBar player={player} peaks={peaks} look="pill" className="pointer-events-auto">
          <Button variant="ghost" size="sm" title="Speed" aria-label={`Speed ${speed}x`} onClick={changeSpeed} className="w-9 shrink-0 rounded-full px-0 tabular-nums">{speed}×</Button>
        </SoundBar>
      )}
    </div>
  );
}
