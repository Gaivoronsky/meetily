import React from 'react';
import Link from 'next/link';
import { useRouter } from 'next/navigation';
import { ChevronLeft, GripVertical } from 'lucide-react';
import { EditableTitle } from '@/components/EditableTitle';
import { MeetingProgram } from '@/components/Meetings/MeetingProgram';
import { SpeakerAvatars } from '@/components/SpeakerAvatars';
import { Button } from '@/components/ui/button';
import { PageHeader } from '@/components/ui/page-header';
import { useMeetingCards } from '@/hooks/useMeetingCards';
import { usePlatform } from '@/hooks/usePlatform';
import type { MeetingSpeaker } from '@/lib/speakers';
import { dayLabel, meetingLength, timeOfDay } from '@/lib/time';
import type { Program } from '@/types';

/** To the place and the search from before, if the meeting was opened at a remark */
function BackToPerson() {
  const router = useRouter();
  return <Button variant="glass" size="icon" title="Back" aria-label="Back" onClick={() => router.back()}><ChevronLeft /></Button>;
}

/** `isFromPerson`: the page of a person has opened the meeting, at a remark or from a sample of the voice */
export function BackButton({ isFromPerson }: { isFromPerson: boolean }) {
  if (isFromPerson) return <BackToPerson />;
  return (
    <Button asChild variant="glass" size="icon">
      <Link href="/meetings" title="Back to meetings" aria-label="Back to meetings"><ChevronLeft /></Link>
    </Button>
  );
}

/** For the mouse only: the menu of the meeting gives the same file. The header around it would move the window. */
function DragHandle({ onDragOut }: { onDragOut: () => void }) {
  return (
    <span
      draggable
      aria-hidden="true"
      data-tauri-drag-region="false"
      title="Drag the meeting into another program, as a Markdown file"
      onDragStart={(event) => { event.preventDefault(); onDragOut(); }}
      className="shrink-0 cursor-grab rounded-sm py-0.5 text-ink-muted hover:bg-hover hover:text-ink"
    >
      <GripVertical className="size-3.5" />
    </span>
  );
}

interface MeetingHeaderProps {
  meeting: { id: string; created_at: string; program?: Program };
  title: string;
  onRename: (title: string) => Promise<void>;
  /** The mouse has begun to drag the meeting. Missing if there is nothing in it. */
  onDragOut?: () => void;
  speakers: MeetingSpeaker[];
  /** For the way back, see `BackButton` */
  isFromPerson?: boolean;
  /** Buttons on the right */
  children: React.ReactNode;
}

export function MeetingHeader({ meeting, title, onRename, onDragOut, speakers, isFromPerson = false, children }: MeetingHeaderProps) {
  const { cards } = useMeetingCards();
  const isMac = usePlatform() === 'macos';
  const seconds = cards?.find(({ id }) => id === meeting.id)?.seconds;
  const started = new Date(meeting.created_at);
  const details = [
    Number.isNaN(started.getTime()) ? null : `${dayLabel(started)}, ${timeOfDay(started)}`,
    seconds ? meetingLength(seconds) : null,
  ].filter(Boolean).join(' · ');

  return (
    <PageHeader
      className="border-b pl-3"
      leading={<BackButton isFromPerson={isFromPerson} />}
      title={(
        <span className="flex items-center gap-0.5">
          <EditableTitle title={title} onSave={onRename} label="Meeting title" className="h-5 min-w-0" />
          {isMac && onDragOut && <DragHandle onDragOut={onDragOut} />}
        </span>
      )}
      details={(
        <div className="flex h-5 items-center gap-1.5 pl-[5px] text-xs tabular-nums text-ink-muted">
          {meeting.program && <><MeetingProgram program={meeting.program} /><span aria-hidden="true">·</span></>}
          <span className="shrink-0">{details}</span>
          <SpeakerAvatars speakers={speakers} />
        </div>
      )}
    >
      {children}
    </PageHeader>
  );
}
