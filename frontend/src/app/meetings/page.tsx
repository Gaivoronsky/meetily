'use client';

import React, { useEffect, useMemo, useRef, useState } from 'react';
import { useRouter } from 'next/navigation';
import { invoke } from '@tauri-apps/api/core';
import { FileAudio, FileText, Loader2, Mic, Plus, Search, X } from 'lucide-react';
import { EmptyState, MeetingsPending } from '@/components/Meetings/EmptyState';
import { MeetingsTimeline } from '@/components/Meetings/MeetingsTimeline';
import { MeetingFilterMenu } from '@/components/Meetings/MeetingFilterMenu';
import { filterMeetings, findMeetings, isFiltering, NO_FILTER } from '@/components/Meetings/search';
import { useMeetingActions } from '@/components/Meetings/useMeetingActions';
import { useMeetingSearch } from '@/components/Meetings/useMeetingSearch';
import { useSidebar } from '@/components/Sidebar/SidebarProvider';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Input } from '@/components/ui/input';
import { PageHeader } from '@/components/ui/page-header';
import { useConfig } from '@/contexts/ConfigContext';
import { useImportDialog } from '@/contexts/ImportDialogContext';
import { RecordingStatus, useRecordingState } from '@/contexts/RecordingStateContext';
import { type MeetingCard, useMeetingCards } from '@/hooks/useMeetingCards';
import { usePlatform } from '@/hooks/usePlatform';
import { discussInClaude } from '@/lib/discussInClaude';
import { savedSummary } from '@/lib/meetingFile';
import { toast } from 'sonner';

/** A new recording can start: nothing is being recorded or saved, and no saved meeting is about to open. */
const READY = [RecordingStatus.IDLE, RecordingStatus.ERROR];

const discuss = (card: MeetingCard) => void discussInClaude(card, () => savedSummary(card.id));

// Kept for the way back from a meeting
let lastFilter = NO_FILTER;

export default function MeetingsPage() {
  const { cards, error, reload } = useMeetingCards();
  const { currentMeeting, setCurrentMeeting, meetingSearch, setMeetingSearch, handleRecordingToggle, refetchMeetings } = useSidebar();
  const router = useRouter();
  const { isRecording, status } = useRecordingState();
  const { betaFeatures } = useConfig();
  const { openImportDialog } = useImportDialog();
  const { startRename, startDelete, dialogs } = useMeetingActions();
  const canRecord = !isRecording && READY.includes(status);
  const isMac = usePlatform() === 'macos';

  const listRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const searchButtonRef = useRef<HTMLButtonElement>(null);
  const isSearchOpen = meetingSearch !== null;
  const [filter, setFilter] = useState(lastFilter);
  useEffect(() => { lastFilter = filter; }, [filter]);
  const { query, matches, isSearching, isReady, error: searchError } = useMeetingSearch(meetingSearch ?? '');
  const shown = useMemo(
    () => (cards && isReady ? filterMeetings(findMeetings(cards, query, matches), filter) : null),
    [cards, isReady, query, matches, filter],
  );

  /** From another program. It has no sound. */
  const importText = async () => {
    try {
      const imported = await invoke<{ id: string; title: string; lines: number } | null>('import_text_meeting');
      if (!imported) return;
      await refetchMeetings();
      toast.success('Transcript imported', { description: `${imported.title}: ${imported.lines} ${imported.lines === 1 ? 'line' : 'lines'}` });
      setCurrentMeeting({ id: imported.id, title: imported.title });
      router.push(`/meeting-details?id=${imported.id}`);
    } catch (error) {
      toast.error('Could not import the transcript', { description: String(error), duration: 10_000 });
    }
  };

  const closeSearch = () => {
    setMeetingSearch(null);
    searchButtonRef.current?.focus();
  };

  useEffect(() => { listRef.current?.scrollTo({ top: 0 }); }, [query, filter]);

  // Back from a meeting: the list shows the place where it was opened. After the effect above, which would lose it
  const isLoaded = shown !== null;
  useEffect(() => {
    if (isLoaded && currentMeeting) document.getElementById(currentMeeting.id)?.scrollIntoView({ block: 'center' });
  }, [isLoaded]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      // Another key on some keyboard layouts, such as the Russian one
      const isF = event.key.toLowerCase() === 'f' || event.code === 'KeyF';
      if ((event.metaKey || event.ctrlKey) && isF) {
        if (event.target instanceof Element && event.target.closest('[role="dialog"]')) return;
        event.preventDefault();
        if (isSearchOpen) {
          searchRef.current?.focus();
          searchRef.current?.select();
        } else {
          setMeetingSearch('');
        }
      } else if (event.key === 'Escape' && isSearchOpen && !event.defaultPrevented) {
        // Menus and dialogs prevent the default when they close
        closeSearch();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [isSearchOpen, setMeetingSearch]);

  const importButton = betaFeatures.importAndRetranscribe && (
    <Button variant="secondary" onClick={() => openImportDialog()}><FileAudio /> Import audio</Button>
  );

  let content: React.ReactNode;
  if (!cards || !shown) {
    content = <MeetingsPending error={error} reload={reload} />;
  } else if (cards.length === 0) {
    content = (
      <EmptyState
        title="No meetings yet"
        description="Everything you record or import appears here, with its transcript, summary and speakers."
      >
        {importButton}
        <Button disabled={!canRecord} onClick={handleRecordingToggle}><Mic /> Start recording</Button>
      </EmptyState>
    );
  } else if (shown.length === 0 && isFiltering(filter)) {
    content = (
      <EmptyState title="No such meetings" description={query ? `The filter hides everything that was found for “${query}”, or there is nothing.` : 'The filter hides all meetings.'}>
        <Button variant="secondary" onClick={() => setFilter(NO_FILTER)}>Turn the filter off</Button>
      </EmptyState>
    );
  } else if (shown.length === 0) {
    content = (
      <EmptyState title={`Nothing found for “${query}”`} description={`The search looks in the titles${isMac ? ', in the names of the programs' : ''} and in what was said.`}>
        <Button variant="secondary" onClick={closeSearch}>Show all meetings</Button>
      </EmptyState>
    );
  } else {
    content = (
      <MeetingsTimeline
        cards={shown} query={query} matches={matches}
        onOpen={setCurrentMeeting} onRename={startRename} onDiscuss={isMac ? discuss : undefined} onDelete={startDelete}
      />
    );
  }

  return (
    <div className="flex h-full flex-col">
      <PageHeader title="Meetings">
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant="glass" size="icon" title="New meeting"><Plus /></Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem disabled={!canRecord} onSelect={handleRecordingToggle}><Mic /> Start recording</DropdownMenuItem>
            {betaFeatures.importAndRetranscribe && (
              <DropdownMenuItem onSelect={() => openImportDialog()}><FileAudio /> Import audio</DropdownMenuItem>
            )}
            <DropdownMenuItem onSelect={() => void importText()}><FileText /> Import a transcript</DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
        {isSearchOpen && (
          <div className="relative w-64">
            {isSearching
              ? <Loader2 className="absolute left-2.5 top-[7px] size-3.5 animate-spin text-ink-muted" />
              : <Search className="absolute left-2.5 top-[7px] size-3.5 text-ink-muted" />}
            <Input
              ref={searchRef}
              // Not on the way back from a found meeting
              autoFocus={meetingSearch === ''}
              aria-label="Search meetings"
              placeholder="Titles and transcripts"
              value={meetingSearch}
              onChange={(event) => setMeetingSearch(event.target.value)}
              className="rounded-full pl-8 pr-3"
            />
          </div>
        )}
        {cards && cards.length > 0 && <MeetingFilterMenu cards={cards} value={filter} onChange={setFilter} />}
        <Button
          ref={searchButtonRef} variant="glass" size="icon" title={isSearchOpen ? 'Close search' : 'Search meetings'}
          onClick={isSearchOpen ? closeSearch : () => setMeetingSearch('')}
        >
          {isSearchOpen ? <X /> : <Search />}
        </Button>
      </PageHeader>
      <div ref={listRef} className="min-h-0 flex-1 overflow-y-scroll px-5 pb-6 pt-3">
        {searchError && (
          <p role="alert" className="selectable mx-auto max-w-[720px] break-words pb-3 text-center text-warn-ink">
            Only the titles were searched. {searchError}
          </p>
        )}
        {content}
      </div>
      <p role="status" className="sr-only">
        {shown && (query || isFiltering(filter)) && !isSearching ? `${shown.length} ${shown.length === 1 ? 'meeting' : 'meetings'} found` : ''}
      </p>
      {dialogs}
    </div>
  );
}
