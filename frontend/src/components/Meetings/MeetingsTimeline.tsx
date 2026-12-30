import React, { memo } from 'react';
import { MoreHorizontal, Pencil, Trash2 } from 'lucide-react';
import { ClaudeIcon } from '@/components/MeetingDetails/DiscussInClaude';
import { SpeakerAvatars } from '@/components/SpeakerAvatars';
import type { CurrentMeeting } from '@/components/Sidebar/SidebarProvider';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import type { MeetingCard } from '@/hooks/useMeetingCards';
import { groupByDay, meetingLength, timeOfDay } from '@/lib/time';
import { Highlighted, MeetingLink } from './MeetingLink';
import { MeetingProgram } from './MeetingProgram';
import { snippet } from './search';

interface MeetingActions {
  onOpen: (meeting: CurrentMeeting) => void;
  onRename: (meeting: CurrentMeeting) => void;
  /** Missing where the Claude app cannot be opened with a text */
  onDiscuss?: (card: MeetingCard) => void;
  onDelete: (meeting: CurrentMeeting) => void;
}

interface TimelineItemProps extends MeetingActions {
  card: MeetingCard;
  query: string;
  /** Text around the match in the transcript */
  match?: string;
}

function TimelineItem({ card, query, match, onOpen, onRename, onDiscuss, onDelete }: TimelineItemProps) {
  const text = match === undefined ? card.excerpt : snippet(match, query);
  return (
    // Cards outside the window are not laid out, so that hundreds of them scroll smoothly
    <li id={card.id} className="group flex gap-3 [contain-intrinsic-size:auto_68px] [content-visibility:auto]">
      <div className="w-[88px] shrink-0 pt-[17px] text-right tabular-nums text-ink-muted">
        {card.started && <p className="text-ctl">{timeOfDay(new Date(card.started))}</p>}
        <p className="text-xs">{meetingLength(card.seconds)}</p>
      </div>
      <span aria-hidden="true" className="mt-[22px] size-[5px] shrink-0 rounded-full bg-ink-faint" />
      <article className="relative min-w-0 flex-1 rounded-card border border-line bg-card px-4 py-3.5 hover:bg-raised has-[[data-state=open]]:bg-raised">
        <div className="flex items-center gap-2">
          <MeetingLink meeting={card} onOpen={onOpen} query={query} />
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button
                variant="ghost" size="icon" title="More actions" aria-label={`More actions for ${card.title}`}
                className="relative z-10 -my-1.5 opacity-0 focus-visible:opacity-100 group-hover:opacity-100 data-[state=open]:opacity-100"
              >
                <MoreHorizontal />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              <DropdownMenuItem onSelect={() => onRename(card)}><Pencil /> Rename</DropdownMenuItem>
              {onDiscuss && <DropdownMenuItem onSelect={() => onDiscuss(card)}><ClaudeIcon /> Discuss in Claude</DropdownMenuItem>}
              <DropdownMenuItem onSelect={() => onDelete(card)} className="text-danger-ink focus:bg-danger-soft focus:text-danger-ink"><Trash2 /> Delete</DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
          <SpeakerAvatars speakers={card.speakers} />
        </div>
        {text && (
          <p className="mt-0.5 line-clamp-2 text-ink-muted">
            <Highlighted text={text} query={match === undefined ? '' : query} />
          </p>
        )}
        {card.program && <p className="mt-1 flex h-4 items-center gap-1.5 text-ctl text-ink-muted"><MeetingProgram program={card.program} query={query} /></p>}
      </article>
    </li>
  );
}

interface MeetingsTimelineProps extends MeetingActions {
  cards: MeetingCard[];
  query: string;
  matches: Map<string, string>;
}

/** Meetings by day, with the time on the left. */
export const MeetingsTimeline = memo(function MeetingsTimeline({ cards, query, matches, ...actions }: MeetingsTimelineProps) {
  return (
    <div className="mx-auto max-w-[720px]">
      {groupByDay(cards).map(({ day, items }) => (
        <section key={day} className="mb-5">
          <h2 className="mb-2 ml-[121px] text-xs font-medium text-ink-muted">{day}</h2>
          <ul className="space-y-2">
            {items.map((card) => (
              <TimelineItem key={card.id} card={card} query={query} match={matches.get(card.id)} {...actions} />
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
});
