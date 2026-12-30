import React from 'react';
import { SpeakerAvatars } from '@/components/SpeakerAvatars';
import type { CurrentMeeting } from '@/components/Sidebar/SidebarProvider';
import type { MeetingCard } from '@/hooks/useMeetingCards';
import { meetingLength, timeOfDay } from '@/lib/time';
import { MeetingLink } from './MeetingLink';
import { MeetingProgram } from './MeetingProgram';

/** A meeting in a short list: everything in two lines. */
export function MeetingRow({ card, onOpen }: { card: MeetingCard; onOpen: (meeting: CurrentMeeting) => void }) {
  const facts = [card.started && timeOfDay(new Date(card.started)), meetingLength(card.seconds)].filter(Boolean);
  return (
    <li className="relative flex min-h-[60px] items-center gap-4 rounded-card border border-line bg-card px-4 py-2.5 hover:bg-raised">
      <div className="min-w-0 flex-1">
        <MeetingLink meeting={card} onOpen={onOpen} />
        <p className="mt-0.5 flex items-center gap-1.5 text-ctl text-ink-muted">
          {card.program && <><MeetingProgram program={card.program} /><span aria-hidden="true">·</span></>}
          <span className="min-w-0 flex-1 truncate">
            <span className="tabular-nums">{facts.join(' · ')}</span>
            {card.excerpt && ` · ${card.excerpt}`}
          </span>
        </p>
      </div>
      <SpeakerAvatars speakers={card.speakers} />
    </li>
  );
}
