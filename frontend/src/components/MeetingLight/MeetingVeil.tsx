import React, { useEffect, useState } from 'react';
import { RefuseCompany } from '@/components/MeetingDetails/SpeakerProgress';
import { Button } from '@/components/ui/button';
import { type MeetingStage, type Recognized, useMeetingStage } from '@/contexts/MeetingStageContext';
import { speakerColor } from '@/lib/speakers';
import { cn } from '@/lib/utils';

/** Opaque: the light can be behind it, and leans to the pointer */
const FLOATING = 'rounded-full border border-line-strong bg-popover shadow-float hover:bg-popover';

/** What goes on, in large letters. The words before stay until they are out of sight. Stage tells it to a screen reader */
function Caption({ text }: { text: string }) {
  const [told, setTold] = useState([{ number: 0, text }]);
  const newest = told[told.length - 1];
  if (newest.text !== text) setTold([newest, { number: newest.number + 1, text }]);
  return (
    <p className="grid min-h-[34px] text-balance text-[24px] font-[550] leading-[34px] tracking-[-0.01em]">
      {told.map(({ number, text: words }) => {
        const isOver = number !== newest.number;
        return (
          <span key={number} aria-hidden={isOver || undefined} className={cn('[grid-area:1/1]', isOver ? 'out-of-focus' : 'into-focus')}>{words}</span>
        );
      })}
    </p>
  );
}

function People({ people }: { people: Recognized[] }) {
  return (
    <ul aria-label="Recognized people" className="flex max-w-[560px] flex-wrap justify-center gap-2">
      {people.map(({ key, name }) => (
        <li
          key={key}
          className="into-focus flex h-7 items-center gap-[7px] rounded-full pl-[9px] pr-3"
          // Opaque, as the buttons
          style={{ backgroundColor: `color-mix(in srgb, ${speakerColor(key)} 17%, var(--floating))` }}
        >
          <span aria-hidden="true" className="size-2 shrink-0 rounded-full" style={{ backgroundColor: speakerColor(key) }} />
          <span className="max-w-[240px] truncate" title={name}>{name}</span>
        </li>
      ))}
    </ul>
  );
}

/** Until something of it is seen, see the delay below */
const UNSEEN_MS = 750;

function Veil({ veil, isRising, showText }: Pick<MeetingStage, 'isRising' | 'showText'> & { veil: NonNullable<MeetingStage['veil']> }) {
  const { caption, names, meetingId, job } = veil;
  const [isSeen, setIsSeen] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setIsSeen(true), UNSEEN_MS);
    return () => clearTimeout(timer);
  }, []);
  return (
    // The second click of two was meant for a button of the page. In the strip at the top it would zoom the window
    <div className={cn('absolute inset-0 z-[2]', !isSeen && 'pointer-events-none')}>
      {/* The header, which moves the window, is hidden with the page */}
      <div data-tauri-drag-region className="h-[50px]" />
      <div
        className={cn(
          'absolute inset-x-0 top-[37%] flex flex-col items-center gap-3.5 px-6 text-center',
          // The words of the recording sink first
          'duration-500 animate-in fade-in fill-mode-backwards [animation-delay:750ms] motion-reduce:[animation-delay:0s]',
          isRising && 'invisible opacity-0 transition-[opacity,visibility]',
        )}
      >
        <Caption text={caption} />
        <div className="flex min-h-7 items-center">
          {job?.company && meetingId
            ? <RefuseCompany meetingId={meetingId} job={job} variant="ghost" className={cn(FLOATING, 'text-ink')} />
            : names.length > 0 && <People people={names} />}
        </div>
        <Button variant="ghost" className={FLOATING} onClick={showText}>Show the text</Button>
      </div>
    </div>
  );
}

/**
 * Stands over the light in place of the page while a new meeting is processed, or a summary is written that somebody waits
 * for. It covers nothing: Stage hides the page. The buttons keep their places, whatever is told above them.
 */
export function MeetingVeil() {
  const { veil, isRising, showText } = useMeetingStage();
  return veil && <Veil veil={veil} isRising={isRising} showText={showText} />;
}
