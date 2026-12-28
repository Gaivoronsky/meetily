import React from 'react';
import Link from 'next/link';
import { ChevronRight } from 'lucide-react';
import { EmptyState, MeetingsPending } from '@/components/Meetings/EmptyState';
import { MeetingRow } from '@/components/Meetings/MeetingRow';
import { useSidebar } from '@/components/Sidebar/SidebarProvider';
import { Button } from '@/components/ui/button';
import { useDictation } from '@/contexts/DictationContext';
import type { useMeetingCards } from '@/hooks/useMeetingCards';
import { groupByDay } from '@/lib/time';

const SHOWN = 6;
/** The dictations are below */
const SHOWN_WITH_DICTATIONS = 3;

export function RecentMeetings({ cards, error, reload }: ReturnType<typeof useMeetingCards>) {
  const { setCurrentMeeting } = useSidebar();
  const shown = useDictation().overview?.supported === false ? SHOWN : SHOWN_WITH_DICTATIONS;

  if (!cards) return <MeetingsPending error={error} reload={reload} />;
  if (cards.length === 0) {
    return (
      <EmptyState
        title="No meetings yet"
        description="Start a recording when a call begins. The transcript appears while people speak, and the meeting is saved when you stop."
      />
    );
  }
  return (
    <section>
      <div className="flex items-center justify-between">
        <h2 className="font-semibold">Recent meetings</h2>
        <Button asChild variant="ghost" size="sm" className="-mr-2 text-ink-muted">
          <Link href="/meetings">All meetings <ChevronRight /></Link>
        </Button>
      </div>
      {groupByDay(cards.slice(0, shown)).map(({ day, items }) => (
        <div key={day} className="mt-3">
          <h3 className="mb-2 ml-1 text-xs font-medium text-ink-muted">{day}</h3>
          <ul className="space-y-2">
            {items.map((card) => <MeetingRow key={card.id} card={card} onOpen={setCurrentMeeting} />)}
          </ul>
        </div>
      ))}
    </section>
  );
}
