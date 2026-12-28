import React from 'react';
import { speakerColor, speakerName, type MeetingSpeaker } from '@/lib/speakers';

const MOST = 4;

/** Overlapping circles with the first letters of the speakers of a meeting. */
export function SpeakerAvatars({ speakers }: { speakers: MeetingSpeaker[] }) {
  if (speakers.length === 0) return null;
  const names = speakers.map(({ key }) => speakerName(key, speakers));
  return (
    <span role="img" aria-label={`Speakers: ${names.join(', ')}`} title={names.join(', ')} className="flex shrink-0 pl-1">
      {speakers.slice(0, MOST).map(({ key, name }, index) => (
        <span
          key={key}
          className="-ml-1 flex size-5 items-center justify-center rounded-full border text-2xs font-semibold"
          style={{
            color: speakerColor(key),
            borderColor: speakerColor(key),
            // Opaque, so that the circle behind does not show through
            backgroundColor: `color-mix(in srgb, ${speakerColor(key)} 22%, var(--avatar))`,
            zIndex: MOST - index,
          }}
        >
          {name ? Array.from(name.trim())[0]?.toUpperCase() : names[index].replace(/\D/g, '')}
        </span>
      ))}
      {speakers.length > MOST && (
        <span className="ml-1 self-center text-xs text-ink-muted">+{speakers.length - MOST}</span>
      )}
    </span>
  );
}
