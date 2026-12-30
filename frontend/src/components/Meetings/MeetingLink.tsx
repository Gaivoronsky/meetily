import React from 'react';
import Link from 'next/link';
import type { CurrentMeeting } from '@/components/Sidebar/SidebarProvider';
import { dragOut } from '@/lib/dragOut';
import { savedMeetingFile } from '@/lib/meetingFile';
import { splitByQuery } from './search';

interface HighlightedProps {
  text: string;
  query: string;
  /** Finds the query in the text. Every second piece is marked */
  split?: (text: string, query: string) => string[];
}

export function Highlighted({ text, query, split = splitByQuery }: HighlightedProps) {
  return (
    <>
      {split(text, query).map((piece, index) => (
        index % 2 === 1 ? <mark key={index} className="rounded-[3px] bg-warn-soft text-warn-ink">{piece}</mark> : piece
      ))}
    </>
  );
}

interface MeetingLinkProps {
  meeting: CurrentMeeting & { started: string | null };
  onOpen: (meeting: CurrentMeeting) => void;
  /** Shown in the title */
  query?: string;
}

/**
 * The title of a meeting. The link covers its whole card, which has to be `relative`. Other controls of
 * the card need `relative z-10`. It can be dragged into another program as a Markdown file (macOS).
 */
export function MeetingLink({ meeting: { id, title, started }, onOpen, query = '' }: MeetingLinkProps) {
  return (
    <Link
      href={`/meeting-details?id=${id}`}
      title={title}
      onClick={() => onOpen({ id, title })}
      onDragStart={(event) => {
        // Set in the layout. A hook would ask the system again for each of hundreds of meetings
        if (document.documentElement.dataset.platform === 'macos') void dragOut(event, () => savedMeetingFile({ id, title, started }));
      }}
      className="block min-w-0 flex-1 truncate font-medium text-ink after:absolute after:inset-0 after:z-10 after:rounded-card after:ring-inset after:ring-ring focus-visible:outline-none focus-visible:after:ring-2"
    >
      <Highlighted text={title} query={query} />
    </Link>
  );
}
