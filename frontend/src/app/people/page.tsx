'use client';

import React, { Suspense, useEffect, useState } from 'react';
import { useRouter, useSearchParams } from 'next/navigation';
import { PeopleList } from '@/components/People/PeopleList';
import { PersonPage } from '@/components/People/PersonPage';
import { usePersonActions } from '@/components/People/usePersonActions';
import { PageHeader } from '@/components/ui/page-header';
import { usePeople } from '@/hooks/usePeople';
import { useVoices } from '@/hooks/useVoices';

/** Everybody, or one person with an ID in the address */
function People() {
  const id = useSearchParams().get('id');
  const router = useRouter();
  const { people, error, reload, change } = usePeople();
  const voices = useVoices();
  const { ask, successorOf, dialogs } = usePersonActions({ people, voices, change });
  /** Stays while a person is open */
  const [search, setSearch] = useState('');

  const person = people?.find((one) => one.id === id);
  const isGone = id !== null && people !== null && !person;
  useEffect(() => {
    if (!isGone) return;
    const successor = successorOf(id);
    router.replace(successor ? `/people?id=${successor}` : '/people');
  }, [id, isGone]);

  return (
    <div className="flex h-full flex-col">
      {id === null
        ? <PeopleList people={people} voices={voices} error={error} reload={reload} search={search} onSearch={setSearch} onAsk={ask} />
        : <PersonPage key={id} id={id} person={person} error={error} reload={reload} onAsk={ask} />}
      {dialogs}
    </div>
  );
}

export default function PeoplePage() {
  return (
    // The address is known only in the app: the page is exported without one
    <Suspense fallback={<PageHeader title="People" />}>
      <People />
    </Suspense>
  );
}
