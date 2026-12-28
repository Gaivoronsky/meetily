import React, { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Loader2, Search, X } from 'lucide-react';
import { toast } from 'sonner';
import { ConfirmationModal } from '@/components/ConfirmationModel/confirmation-modal';
import { EmptyState } from '@/components/Meetings/EmptyState';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { useDictation } from '@/contexts/DictationContext';
import { shortcutName } from '@/lib/shortcut';
import { dayLabel, groupByDay } from '@/lib/time';
import { DictationCard } from './DictationCard';
import { useDictations } from './useDictations';

/** The history of dictations by day, with a search. */
export function Dictations() {
  const { overview, error: settingsError } = useDictation();
  const [search, setSearch] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const { dictations, error, reload, showMore } = useDictations(query);
  const [openId, setOpenId] = useState<string | null>(null);
  const [deletedId, setDeletedId] = useState<string | null>(null);
  const searchButton = useRef<HTMLButtonElement>(null);

  // Not for every letter
  useEffect(() => {
    const timer = setTimeout(() => setQuery(search?.trim() ?? ''), 150);
    return () => clearTimeout(timer);
  }, [search]);

  const remove = async () => {
    const id = deletedId;
    setDeletedId(null);
    try {
      await invoke('delete_dictation', { id });
    } catch (reason) {
      toast.error('Could not delete the dictation', { description: String(reason) });
    }
    await reload();
  };
  const closeSearch = () => {
    setSearch(null);
    searchButton.current?.focus();
  };

  // The history can be read even if the settings cannot
  if (overview ? !overview.supported : !settingsError) return null;
  const shortcut = overview?.settings.shortcut;
  let content: React.ReactNode;
  if (error !== null) {
    content = (
      <EmptyState title="Could not load the dictations" description={<span className="selectable break-words">{error}</span>}>
        <Button variant="secondary" onClick={reload}>Try again</Button>
      </EmptyState>
    );
  } else if (!dictations) {
    content = (
      <p role="status" className="flex items-center justify-center gap-2 py-10 text-ink-muted animate-in fade-in fill-mode-both delay-300">
        <Loader2 className="size-3.5 animate-spin" /> Loading dictations...
      </p>
    );
  } else if (dictations.length === 0) {
    content = query
      ? <EmptyState title={`Nothing found for “${query}”`} description="The search looks in the texts and in the names of the programs." />
      : (
        <EmptyState
          title="No dictations yet"
          description={shortcut
            ? `Put the cursor into any text field, press ${shortcutName(shortcut)} and speak. Press it again to insert the text.`
            : 'Choose a shortcut in the settings, then dictate into any program.'}
        />
      );
  } else {
    const days = groupByDay(dictations.map((dictation) => ({ dictation, started: dictation.created_at })));
    content = days.map(({ day, items }) => (
      <div key={day} className="mt-3">
        {day !== dayLabel(new Date()) && <h3 className="mb-2 ml-1 text-xs font-medium text-ink-muted">{day}</h3>}
        <ul className="space-y-2">
          {items.map(({ dictation }) => (
            <DictationCard
              key={dictation.id} dictation={dictation} isOpen={openId === dictation.id}
              onToggle={() => setOpenId(openId === dictation.id ? null : dictation.id)}
              onDelete={() => setDeletedId(dictation.id)} onChanged={reload}
            />
          ))}
        </ul>
      </div>
    ));
  }

  return (
    <section>
      <div className="flex h-7 items-center justify-between gap-3">
        <h2 className="font-semibold">Dictations</h2>
        <div className="flex items-center gap-1">
          {search !== null && (
            <Input
              autoFocus aria-label="Search dictations" placeholder="Texts and programs" value={search}
              onChange={(event) => setSearch(event.target.value)}
              onKeyDown={(event) => { if (event.key === 'Escape') { event.stopPropagation(); closeSearch(); } }}
              className="w-56 rounded-full px-3"
            />
          )}
          {(search !== null || (dictations?.length ?? 0) > 0) && (
            <Button
              ref={searchButton} variant="ghost" size="icon" title={search === null ? 'Search dictations' : 'Close search'}
              onClick={() => (search === null ? setSearch('') : closeSearch())}
            >
              {search === null ? <Search /> : <X />}
            </Button>
          )}
        </div>
      </div>
      {settingsError !== null && !overview && (
        <p role="alert" className="selectable mt-2 break-words text-ctl text-warn-ink">Dictation does not work now, its settings cannot be read. {settingsError}</p>
      )}
      {content}
      {showMore && <div className="mt-3 text-center"><Button variant="ghost" onClick={showMore}>Show more</Button></div>}
      <ConfirmationModal
        isOpen={deletedId !== null} onCancel={() => setDeletedId(null)} onConfirm={remove}
        text="The text and the sound of this dictation will be deleted. This cannot be undone."
      />
    </section>
  );
}
