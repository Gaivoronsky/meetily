import { useEffect, useState } from 'react';
import type { Levels } from '@/lib/meetingLight';
import { watchLevels } from '@/lib/recordingLevels';

const SILENCE: Levels = { you: 0, others: 0 };
/** One for each bar */
const NOTHING_HEARD = Array.from({ length: 11 }, () => SILENCE);
/** So much of a bar stays in silence */
const LOWEST = 0.16;

const isSilent = ({ you, others }: Levels) => you === 0 && others === 0;
const colorOf = ({ you, others }: Levels) => (you >= others ? 'var(--speaker-0)' : 'var(--speaker-1)');

/** How loud the last second was, the newest on the right: blue where the user is louder, green where the others are. */
export function VoiceWave({ isPaused }: { isPaused: boolean }) {
  const [heard, setHeard] = useState(NOTHING_HEARD);

  useEffect(() => {
    if (isPaused) return;
    const stop = watchLevels((levels) => {
      if (document.visibilityState !== 'visible') return;
      setHeard((last) => (isSilent(levels) && last.every(isSilent) ? last : [...last.slice(1), levels]));
    });
    return () => {
      stop();
      // In a pause no levels come, and the last ones would stay
      setHeard(NOTHING_HEARD);
    };
  }, [isPaused]);

  return (
    <span aria-hidden="true" className="flex items-center gap-0.5">
      {heard.map((levels, index) => (
        <span
          key={index}
          className="h-[22px] w-[3px] rounded-full transition-transform duration-100"
          style={{
            transform: `scaleY(${LOWEST + (1 - LOWEST) * Math.max(levels.you, levels.others)})`,
            background: isSilent(levels) ? 'var(--ink-faint)' : colorOf(levels),
          }}
        />
      ))}
    </span>
  );
}
