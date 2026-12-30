import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { useSidebar } from '@/components/Sidebar/SidebarProvider';
import type { MeetingSpeaker } from '@/lib/speakers';
import type { Program } from '@/types';

/** What lists show about a meeting, see src-tauri/src/meeting_cards.rs. */
export interface MeetingCard {
  id: string;
  title: string;
  /** RFC 3339 in local time, or null if the date is unknown */
  started: string | null;
  seconds: number;
  speakers: MeetingSpeaker[];
  /** Beginning of the summary */
  excerpt: string | null;
  /** ID of the template of the summary */
  template: string | null;
  /** Who was invited, as the calendar says */
  attendees: string[];
  /** In which the call was held */
  program: Program | null;
}

// Shown at once on the next page, until the new answer is there
let lastCards: MeetingCard[] | null = null;

/** So that a deleted meeting does not appear again for a moment */
export function forgetMeetingCard(id: string) {
  lastCards = lastCards?.filter((card) => card.id !== id) ?? null;
}

/** Newest first. Loaded again whenever the list of meetings changes: a new, renamed or deleted one. */
export function useMeetingCards() {
  const { meetings } = useSidebar();
  const [cards, setCards] = useState(lastCards);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let isCurrent = true;
    invoke<MeetingCard[]>('get_meeting_cards')
      .then((loaded) => {
        if (!isCurrent) return;
        lastCards = loaded;
        setCards(loaded);
        setError(null);
      })
      .catch((reason) => {
        if (!isCurrent) return;
        // An old list would hide that something is wrong
        lastCards = null;
        setCards(null);
        setError(String(reason));
      });
    return () => { isCurrent = false; };
  }, [meetings, attempt]);

  const reload = useCallback(() => {
    setError(null);
    setAttempt((count) => count + 1);
  }, []);

  /** `cards` is null until they are loaded */
  return { cards, error, reload };
}
