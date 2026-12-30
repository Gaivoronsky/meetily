import React from 'react';
import Link from 'next/link';
import { MoreHorizontal, Search } from 'lucide-react';
import { EmptyState, Pending } from '@/components/Meetings/EmptyState';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { PageHeader } from '@/components/ui/page-header';
import { findPeople, personInWords, type Person } from '@/lib/people';
import { PersonMenu, type PersonMenuProps } from './usePersonActions';

interface PeopleListProps extends Pick<PersonMenuProps, 'onAsk'> {
  /** Null until they are loaded */
  people: Person[] | null;
  error: string | null;
  reload: () => void;
  search: string;
  onSearch: (text: string) => void;
}

export function PeopleList({ people, error, reload, search, onSearch, onAsk }: PeopleListProps) {
  const shown = people && findPeople(people, search);

  let content: React.ReactNode;
  if (!people || !shown) {
    content = <Pending what="people" error={error} reload={reload} />;
  } else if (people.length === 0) {
    content = <EmptyState title="No people yet" description="Give a speaker of a meeting a name, and the person appears here." />;
  } else if (shown.length === 0) {
    content = (
      <EmptyState title={`Nobody found for “${search.trim()}”`}>
        <Button variant="secondary" onClick={() => onSearch('')}>Show all people</Button>
      </EmptyState>
    );
  } else {
    content = (
      <ul className="mx-auto max-w-[720px] overflow-hidden rounded-card border border-line bg-card [&>*+*]:border-t">
        {shown.map((person) => (
          <li key={person.id} className="group flex min-h-[46px] items-stretch hover:bg-hover has-[[data-state=open]]:bg-hover">
            <Link
              href={`/people?id=${person.id}`} aria-label={`${person.name}, ${personInWords(person)}`}
              className="flex min-w-0 flex-1 items-center gap-4 rounded-card pl-4 pr-2 ring-inset ring-ring focus-visible:outline-none focus-visible:ring-2"
            >
              <span title={person.name} className="min-w-0 flex-1 truncate font-medium text-ink">{person.name}</span>
              <span className="shrink-0 text-ctl tabular-nums text-ink-muted">{personInWords(person)}</span>
            </Link>
            <PersonMenu person={person} onAsk={onAsk}>
              <Button
                variant="ghost" size="icon" title="More actions" aria-label={`More actions for ${person.name}`}
                className="mr-3 self-center opacity-0 focus-visible:opacity-100 group-hover:opacity-100 data-[state=open]:opacity-100"
              >
                <MoreHorizontal />
              </Button>
            </PersonMenu>
          </li>
        ))}
      </ul>
    );
  }

  return (
    <>
      <PageHeader title="People">
        {people && people.length > 0 && (
          <div className="relative w-64">
            <Search className="absolute left-2.5 top-[7px] size-3.5 text-ink-muted" />
            <Input
              aria-label="Search people" placeholder="Search" value={search}
              onChange={(event) => onSearch(event.target.value)} className="rounded-full pl-8 pr-3"
            />
          </div>
        )}
      </PageHeader>
      <div className="min-h-0 flex-1 overflow-y-scroll px-5 pb-6 pt-3">{content}</div>
      <p role="status" className="sr-only">
        {shown && search.trim() ? `${shown.length} ${shown.length === 1 ? 'person' : 'people'} found` : ''}
      </p>
    </>
  );
}
