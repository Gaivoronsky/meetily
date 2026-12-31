import React, { memo, useMemo } from 'react';
import Link from 'next/link';
import { MoreHorizontal, Search } from 'lucide-react';
import { EmptyState, Pending } from '@/components/Meetings/EmptyState';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { PageHeader } from '@/components/ui/page-header';
import { findPeople, personInWords, type Person } from '@/lib/people';
import type { KnownVoice } from '@/lib/voices';
import { PlayButton, type SamplePlayer, useSamplePlayer } from './SamplePlayer';
import { PersonMenu, type PersonMenuProps } from './usePersonActions';

interface PersonRowProps extends Omit<SamplePlayer, 'id'>, Pick<PersonMenuProps, 'person' | 'onAsk'> {
  /** The best sample of this person */
  id?: string;
  /** Others have a voice, and this person has none */
  hasNoVoice: boolean;
}

/** During a recording the list is drawn twice a second, and the rows are not. */
const PersonRow = memo(function PersonRow({ person, onAsk, hasNoVoice, id, state, whyQuiet, onToggle }: PersonRowProps) {
  const { name } = person;
  const facts = personInWords(person);
  return (
    <li className="group flex min-h-[46px] items-stretch hover:bg-hover has-[[data-state=open]]:bg-hover">
      <Link
        href={`/people?id=${person.id}`} aria-label={`${name}, ${facts}${hasNoVoice ? ', no voice' : ''}`}
        className="flex min-w-0 flex-1 items-center gap-4 rounded-card pl-4 pr-2 ring-inset ring-ring focus-visible:outline-none focus-visible:ring-2"
      >
        <span title={name} className="min-w-0 flex-1 truncate font-medium text-ink">{name}</span>
        <span className="shrink-0 text-ctl tabular-nums text-ink-muted">{facts}</span>
        {/* Where the button is in the other rows */}
        {hasNoVoice && <span className="-mx-2 w-14 shrink-0 text-center text-xs text-ink-muted">no voice</span>}
      </Link>
      {id && (
        <span className="flex w-14 shrink-0 items-center justify-center">
          <PlayButton what={`the voice of ${name}`} id={id} state={state} whyQuiet={whyQuiet} onToggle={onToggle} />
        </span>
      )}
      <PersonMenu person={person} onAsk={onAsk}>
        <Button
          variant="ghost" size="icon" title="More actions" aria-label={`More actions for ${name}`}
          className="mr-3 self-center opacity-0 focus-visible:opacity-100 group-hover:opacity-100 data-[state=open]:opacity-100"
        >
          <MoreHorizontal />
        </Button>
      </PersonMenu>
    </li>
  );
});

interface PeopleListProps extends Pick<PersonMenuProps, 'onAsk'> {
  /** Null until they are loaded */
  people: Person[] | null;
  /** Of one person the best one comes first. Null if they are not known */
  voices: KnownVoice[] | null;
  error: string | null;
  reload: () => void;
  search: string;
  onSearch: (text: string) => void;
}

export function PeopleList({ people, voices, error, reload, search, onSearch, onAsk }: PeopleListProps) {
  const shown = people && findPeople(people, search);
  /** IDs of the best samples, by person */
  const best = useMemo(() => {
    const first = new Map<string, string>();
    for (const { id, person_id } of voices ?? []) if (!first.has(person_id)) first.set(person_id, id);
    return first;
  }, [voices]);
  const { sound, playerOf } = useSamplePlayer((shown ?? []).flatMap(({ id }) => best.get(id) ?? []), false);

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
          <PersonRow key={person.id} person={person} onAsk={onAsk} hasNoVoice={best.size > 0 && !best.has(person.id)} {...playerOf(best.get(person.id))} />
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
      {sound}
      <p role="status" className="sr-only">
        {shown && search.trim() ? `${shown.length} ${shown.length === 1 ? 'person' : 'people'} found` : ''}
      </p>
    </>
  );
}
