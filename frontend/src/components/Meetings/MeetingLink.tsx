import React from 'react';
import Link from 'next/link';
import type { CurrentMeeting } from '@/components/Sidebar/SidebarProvider';
import { splitByQuery } from './search';

export function Highlighted({ text, query }: { text: string; query: string }) {
  return (
    <>
      {splitByQuery(text, query).map((piece, index) => (
        index % 2 === 1 ? <mark key={index} className="rounded-[3px] bg-warn-soft text-warn-ink">{piece}</mark> : piece
      ))}
    </>
  );
}

interface MeetingLinkProps {
  meeting: CurrentMeeting;
  onOpen: (meeting: CurrentMeeting) => void;
  /** Shown in the title */
  query?: string;
}

/**
 * The title of a meeting. The link covers its whole card, which has to be `relative`. Other controls of
 * the card need `relative z-10`.
 */
export function MeetingLink({ meeting: { id, title }, onOpen, query = '' }: MeetingLinkProps) {
  return (
    <Link
      href={`/meeting-details?id=${id}`}
      title={title}
      onClick={() => onOpen({ id, title })}
      className="block min-w-0 flex-1 truncate font-medium text-ink after:absolute after:inset-0 after:z-10 after:rounded-card after:ring-inset after:ring-ring focus-visible:outline-none focus-visible:after:ring-2"
    >
      <Highlighted text={title} query={query} />
    </Link>
  );
}
