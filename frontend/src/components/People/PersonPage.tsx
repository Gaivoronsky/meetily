import React, { memo, useCallback, useEffect, useRef, useState } from 'react';
import Link from 'next/link';
import { ChevronLeft, Ellipsis, Loader2, Search } from 'lucide-react';
import { EmptyState, Pending } from '@/components/Meetings/EmptyState';
import { Highlighted } from '@/components/Meetings/MeetingLink';
import { splitByWords } from '@/components/Meetings/search';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { PageHeader } from '@/components/ui/page-header';
import { lastInWords, meetingsInWords, type Person, type PersonMeeting } from '@/lib/people';
import { formatDuration, meetingLength, startInWords } from '@/lib/time';
import { PersonTasks } from './PersonTasks';
import { PersonMenu, type PersonMenuProps } from './usePersonActions';
import { usePersonMeetings } from './usePersonMeetings';
import { useSamples, VoiceSamples } from './VoiceSamples';

// Somebody can have said something in hundreds of meetings, and hundreds of times in one of them
const MEETINGS_AT_ONCE = 30;
const REMARKS_AT_ONCE = 20;

/** Null for what is less than a second, such as in imported texts without times */
const speechInWords = (seconds: number) => (seconds >= 1 ? `spoke for ${meetingLength(seconds)}` : null);
const inOneLine = (facts: Array<string | null>) => facts.filter(Boolean).join(' · ');

interface RemarksProps {
  /** Whose words are marked */
  query: string;
  /** The remark that is shown in any case */
  startId?: string;
  /** Before the meeting opens at this remark */
  onOpen: (remarkId: string) => void;
}

const MeetingRemarks = memo(function MeetingRemarks({ meeting, query, startId, onOpen }: RemarksProps & { meeting: PersonMeeting }) {
  const { title, started, seconds, remarks } = meeting;
  const [areAllShown, setAreAllShown] = useState(() => remarks.findIndex(({ id }) => id === startId) >= REMARKS_AT_ONCE);
  const hasTimes = remarks.some(({ start }) => start !== null);
  const listRef = useRef<HTMLUListElement>(null);
  const wereAllShown = useRef(areAllShown);
  useEffect(() => {
    if (areAllShown === wereAllShown.current) return;
    wereAllShown.current = areAllShown;
    // The button that had it is gone
    listRef.current?.querySelectorAll('a')[REMARKS_AT_ONCE]?.focus();
  }, [areAllShown]);
  return (
    // Meetings outside the window are not laid out, like the cards of the list of meetings
    <section className="mb-5 [contain-intrinsic-size:auto_300px] [content-visibility:auto]">
      <h2 className="mx-1 mb-2 flex items-baseline gap-2 text-xs text-ink-muted">
        {title.trim() && <span title={title} className="truncate text-sm font-medium text-ink">{title}</span>}
        <span className="shrink-0 tabular-nums">{inOneLine([startInWords(started), speechInWords(seconds)])}</span>
      </h2>
      <ul ref={listRef} className="overflow-hidden rounded-card border border-line bg-card py-1.5">
        {(areAllShown ? remarks : remarks.slice(0, REMARKS_AT_ONCE)).map(({ id, text, start }) => (
          <li key={id} id={id}>
            <Link
              // There are too many of them to load each in advance
              prefetch={false}
              href={`/meeting-details?id=${meeting.id}&line=${id}`} onClick={() => onOpen(id)}
              className="flex items-baseline gap-3 px-4 py-1.5 ring-inset ring-ring hover:bg-hover focus-visible:outline-none focus-visible:ring-2"
            >
              {hasTimes && <span className="w-12 shrink-0 text-right text-xs tabular-nums text-ink-muted">{start !== null && formatDuration(start)}</span>}
              <span className="min-w-0 flex-1 [overflow-wrap:anywhere]"><Highlighted text={text} query={query} split={splitByWords} /></span>
            </Link>
          </li>
        ))}
        {!areAllShown && remarks.length > REMARKS_AT_ONCE && (
          <li className="px-4 py-1.5"><Button variant="ghost" size="sm" onClick={() => setAreAllShown(true)}>Show all {remarks.length}</Button></li>
        )}
      </ul>
    </section>
  );
});

/** With the query as its key, so that every answer begins with a few remarks again. Typing does not draw it. */
const Remarks = memo(function Remarks({ meetings, startId, ...rest }: RemarksProps & { meetings: PersonMeeting[] }) {
  const [count, setCount] = useState(() => (
    Math.max(MEETINGS_AT_ONCE, meetings.findIndex(({ remarks }) => remarks.some(({ id }) => id === startId)) + 1)
  ));
  return (
    <div className="mx-auto max-w-[720px]">
      {meetings.slice(0, count).map((meeting) => <MeetingRemarks key={meeting.id} meeting={meeting} startId={startId} {...rest} />)}
      {count < meetings.length && (
        <div className="text-center"><Button variant="ghost" onClick={() => setCount(count + MEETINGS_AT_ONCE)}>Show more</Button></div>
      )}
    </div>
  );
});

// Kept for the way back from a meeting
let lastVisit: { personId: string; search: string; remarkId: string } | null = null;

interface PersonPageProps extends Pick<PersonMenuProps, 'onAsk'> {
  id: string;
  /** Missing until the people are loaded */
  person?: Person;
  /** Why they could not be loaded */
  error: string | null;
  reload: () => void;
}

/** The voice of a person, and what they said in all meetings. Needs the ID as its key. */
export function PersonPage({ id, person, error, reload, onAsk }: PersonPageProps) {
  /** Until its place is shown again. The same search is a new one after that */
  const [visit, setVisit] = useState(() => (lastVisit?.personId === id ? lastVisit : null));
  useEffect(() => { lastVisit = null; }, []);
  const [search, setSearch] = useState(visit?.search ?? '');
  const { answer, isSearching, retry } = usePersonMeetings(id, search);
  const samples = useSamples(id);
  const listRef = useRef<HTMLDivElement>(null);
  const query = answer?.query ?? '';
  const onOpen = useCallback((remarkId: string) => { lastVisit = { personId: id, search: query, remarkId }; }, [id, query]);

  useEffect(() => { listRef.current?.scrollTo({ top: 0 }); }, [query]);
  // After the effect above, which would lose the place, and with the samples, which would move it
  const isLoaded = person !== undefined && answer?.error === null && (samples.found !== null || samples.error !== null);
  useEffect(() => {
    if (!isLoaded) return;
    if (visit?.search === query) document.getElementById(visit.remarkId)?.scrollIntoView({ block: 'center' });
    setVisit(null);
  }, [isLoaded]);

  let content: React.ReactNode;
  if (!person) {
    content = <Pending what="people" error={error} reload={reload} />;
  } else if (!answer || answer.error !== null) {
    content = <Pending what="meetings" error={answer?.error ?? null} reload={retry} />;
  } else if (answer.meetings.length > 0) {
    content = <Remarks key={query} meetings={answer.meetings} query={query} startId={visit?.search === query ? visit.remarkId : undefined} onOpen={onOpen} />;
  } else if (query) {
    content = <EmptyState title="Nobody said that" description={`The search looks for all words of “${query}” in one remark of ${person.name}.`} />;
  } else {
    content = <EmptyState title="Nothing said yet" description={`What ${person.name} says in a meeting appears here.`} />;
  }

  const found = answer && query ? answer.meetings.reduce((sum, { remarks }) => sum + remarks.length, 0) : null;
  return (
    <>
      <PageHeader
        className="border-b pl-3"
        leading={(
          <Button asChild variant="glass" size="icon">
            <Link href="/people" title="Back to people" aria-label="Back to people"><ChevronLeft /></Link>
          </Button>
        )}
        title={person && <span title={person.name}>{person.name}</span>}
        details={person && (
          <p className="truncate text-xs tabular-nums text-ink-muted">
            {inOneLine([meetingsInWords(person.meetings), speechInWords(person.seconds), lastInWords(person)])}
          </p>
        )}
      >
        {person && person.meetings > 0 && (
          <div className="relative w-64">
            {isSearching
              ? <Loader2 className="absolute left-2.5 top-[7px] size-3.5 animate-spin text-ink-muted" />
              : <Search className="absolute left-2.5 top-[7px] size-3.5 text-ink-muted" />}
            <Input
              aria-label={`Search what ${person.name} said`} placeholder="What was said" value={search}
              onChange={(event) => setSearch(event.target.value)} className="rounded-full pl-8 pr-3"
            />
          </div>
        )}
        {person && (
          <PersonMenu person={person} onAsk={onAsk}>
            <Button variant="glass" size="icon" title="More actions" aria-label={`More actions for ${person.name}`}><Ellipsis /></Button>
          </PersonMenu>
        )}
      </PageHeader>
      <div ref={listRef} className="min-h-0 flex-1 overflow-y-scroll px-5 pb-6 pt-3">
        {person && <VoiceSamples person={person} {...samples} />}
        {person && <PersonTasks person={person} />}
        {content}
      </div>
      <p role="status" className="sr-only">{found !== null && !isSearching ? `${found} ${found === 1 ? 'remark' : 'remarks'} found` : ''}</p>
    </>
  );
}
