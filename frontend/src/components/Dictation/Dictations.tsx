import React, { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { ListChecks, Loader2, Search, X } from 'lucide-react';
import { toast } from 'sonner';
import { ConfirmationModal } from '@/components/ConfirmationModel/confirmation-modal';
import { EmptyState } from '@/components/Meetings/EmptyState';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { useDictation } from '@/contexts/DictationContext';
import { dictationKeys, howToDictate, type Dictation } from '@/lib/dictation';
import { dayLabel, groupByDay } from '@/lib/time';
import { DictationCard } from './DictationCard';
import { LiveCard } from './LiveCard';
import { useDictations } from './useDictations';
import { useLiveDictation } from './useLiveDictation';

/** The history of dictations by day, with a search. */
export function Dictations() {
  const { overview, error: settingsError } = useDictation();
  const [search, setSearch] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const { dictations, error, reload, progress, showMore } = useDictations(query);
  const { listening } = useLiveDictation(reload);
  const [openId, setOpenId] = useState<string | null>(null);
  const [deletedId, setDeletedId] = useState<string | null>(null);
  /** Null while nothing is being selected */
  const [selected, setSelected] = useState<Set<string> | null>(null);
  const [areAllChosen, setAreAllChosen] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const [isDeletingSelected, setIsDeletingSelected] = useState(false);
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
  const chosen = Array.from(selected ?? []);
  // Another search shows others
  useEffect(() => {
    setSelected((all) => all && new Set());
    setAreAllChosen(false);
  }, [query]);
  const selectAll = async () => {
    try {
      // Also what is not on the page yet
      const all = showMore ? await invoke<Dictation[]>('list_dictations', { query, limit: 10_000, offset: 0 }) : dictations ?? [];
      setSelected(new Set(areAllChosen ? [] : all.map(({ id }) => id)));
      setAreAllChosen(!areAllChosen);
    } catch (reason) {
      toast.error('Could not select the dictations', { description: String(reason) });
    }
  };
  const removeSelected = async () => {
    setIsDeletingSelected(false);
    try {
      await invoke('delete_dictations', { ids: chosen });
      setSelected(null);
      setAreAllChosen(false);
      // The button that had the focus is gone
      heading.current?.focus();
    } catch (reason) {
      toast.error('Could not delete the dictations', { description: String(reason) });
    }
    await reload();
  };
  const closeSearch = () => {
    setSearch(null);
    searchButton.current?.focus();
  };

  // The history can be read even if the settings cannot
  if (overview ? !overview.supported : !settingsError) return null;
  const keys = overview && dictationKeys(overview);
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
          description={keys
            ? `Put the cursor into any text field, ${howToDictate(keys)}`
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
              onDelete={() => setDeletedId(dictation.id)} onChanged={reload} progress={progress[dictation.id]} isSelected={selected && selected.has(dictation.id)}
              onSelect={() => { setAreAllChosen(false); setSelected((all) => { const next = new Set(all); if (!next.delete(dictation.id)) next.add(dictation.id); return next; }); }}
            />
          ))}
        </ul>
      </div>
    ));
  }

  // It is no result of a search, and cannot be selected
  const isLiveShown = listening !== null && !query && !selected && error === null;
  return (
    <section>
      <div className="flex h-7 items-center justify-between gap-3">
        <h2 ref={heading} tabIndex={-1} className="font-semibold focus:outline-none">Dictations</h2>
        <div className="flex items-center gap-1">
          {selected && (
            <>
              <Button variant="ghost" onClick={selectAll}>{areAllChosen ? 'Select none' : 'Select all'}</Button>
              <Button variant="destructive" disabled={chosen.length === 0} onClick={() => setIsDeletingSelected(true)}>Delete{chosen.length > 0 && ` ${chosen.length}`}</Button>
            </>
          )}
          {(selected || (dictations?.length ?? 0) > 1) && (
            <Button variant="ghost" size="icon" aria-pressed={selected !== null} title={selected ? 'Stop selecting' : 'Select several'} onClick={() => { setOpenId(null); setSelected(selected ? null : new Set()); setAreAllChosen(false); }}>
              {selected ? <X /> : <ListChecks />}
            </Button>
          )}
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
      {/* As near to the next card as the cards to each other */}
      {isLiveShown && <div className="-mb-1 mt-3"><LiveCard listening={listening} /></div>}
      {!(isLiveShown && dictations?.length === 0) && content}
      {showMore && <div className="mt-3 text-center"><Button variant="ghost" onClick={showMore}>Show more</Button></div>}
      <ConfirmationModal
        isOpen={isDeletingSelected} onCancel={() => setIsDeletingSelected(false)} onConfirm={removeSelected}
        text={`${chosen.length === 1 ? 'One dictation' : `${chosen.length} dictations`} will be deleted with the sound. This cannot be undone.`}
      />
      <ConfirmationModal
        isOpen={deletedId !== null} onCancel={() => setDeletedId(null)} onConfirm={remove}
        text="The text and the sound of this dictation will be deleted. This cannot be undone."
      />
    </section>
  );
}
