import React from 'react';
import Link from 'next/link';
import { ChevronLeft } from 'lucide-react';
import { EditableTitle } from '@/components/EditableTitle';
import { SpeakerAvatars } from '@/components/SpeakerAvatars';
import { Button } from '@/components/ui/button';
import { PageHeader } from '@/components/ui/page-header';
import { useMeetingCards } from '@/hooks/useMeetingCards';
import type { MeetingSpeaker } from '@/lib/speakers';
import { dayLabel, meetingLength, timeOfDay } from '@/lib/time';

export function BackToMeetings() {
  return (
    <Button asChild variant="glass" size="icon">
      <Link href="/meetings" title="Back to meetings" aria-label="Back to meetings"><ChevronLeft /></Link>
    </Button>
  );
}

interface MeetingHeaderProps {
  meeting: { id: string; created_at: string };
  title: string;
  onRename: (title: string) => Promise<void>;
  speakers: MeetingSpeaker[];
  /** Buttons on the right */
  children: React.ReactNode;
}

export function MeetingHeader({ meeting, title, onRename, speakers, children }: MeetingHeaderProps) {
  const { cards } = useMeetingCards();
  const seconds = cards?.find(({ id }) => id === meeting.id)?.seconds;
  const started = new Date(meeting.created_at);
  const details = [
    Number.isNaN(started.getTime()) ? null : `${dayLabel(started)}, ${timeOfDay(started)}`,
    seconds ? meetingLength(seconds) : null,
  ].filter(Boolean).join(' · ');

  return (
    <PageHeader
      className="border-b pl-3"
      leading={<BackToMeetings />}
      title={<EditableTitle title={title} onSave={onRename} label="Meeting title" className="h-5" />}
      details={(
        <div className="flex h-5 items-center gap-1.5 pl-[5px] text-xs tabular-nums text-ink-muted">
          {details}
          <SpeakerAvatars speakers={speakers} />
        </div>
      )}
    >
      {children}
    </PageHeader>
  );
}
