import React, { useEffect, useRef } from 'react';
import { isSameName, meetingsInWords, type Person } from '@/lib/people';
import type { MeetingSpeaker } from '@/lib/speakers';

/** More would be no help */
const MOST_PEOPLE = 6;

export interface Suggestion {
  /** Of the person, or the name of somebody who is none yet */
  id: string;
  name: string;
  hint: string;
  isKnown: boolean;
}

interface Known {
  speakers: MeetingSpeaker[];
  attendees: string[];
  people?: Person[];
  /** Of the people who are speakers of this meeting already. They are not offered */
  hereIds: Array<string | null>;
}

/**
 * People whose name has the typed letters, and then the invited who are nobody yet. As long as the name is the one from
 * before: who else has it, and who was invited.
 */
export function suggestionsFor(name: string, isTyped: boolean, { speakers, attendees, people = [], hereIds }: Known): Suggestion[] {
  const fits = (other: string) => !isTyped || other.toLowerCase().includes(name.toLowerCase());
  const isHere = ({ id }: Person) => hereIds.includes(id);
  const isInvited = (person: Person) => attendees.some((attendee) => isSameName(attendee, person.name));
  const hasName = (person: Person) => isSameName(person.name, name);
  const found = people
    .filter((person) => !isHere(person) && (hasName(person) || (isTyped ? fits(person.name) : isInvited(person))))
    // Two people with this name are told apart only here, so the others must not push them out
    .sort((one, other) => Number(hasName(other)) - Number(hasName(one)))
    .slice(0, MOST_PEOPLE);
  const invited = attendees.filter((attendee) => (
    fits(attendee) && ![...speakers, ...people].some(({ name }) => name && isSameName(name, attendee))
  ));
  return [
    ...found.map(({ id, name, meetings }) => ({ id, name, hint: meetingsInWords(meetings), isKnown: true })),
    ...invited.map((name) => ({ id: name, name, hint: 'invited', isKnown: false })),
  ];
}

interface SuggestionListProps {
  id: string;
  suggestions: Suggestion[];
  /** -1 for none */
  chosenIndex: number;
  onTake: (suggestion: Suggestion) => void;
}

/** The focus stays in the field, which tells screen readers what the arrow keys have chosen. */
export function SuggestionList({ id: listId, suggestions, chosenIndex, onTake }: SuggestionListProps) {
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => { list.current?.children[chosenIndex]?.scrollIntoView({ block: 'nearest' }); }, [chosenIndex]);
  return (
    <div ref={list} id={listId} role="listbox" aria-label="Suggestions" className="max-h-48 overflow-y-auto">
      {suggestions.map((suggestion, index) => (
        <div
          key={suggestion.id} id={`${listId}-${index}`} role="option" aria-selected={index === chosenIndex} onClick={() => onTake(suggestion)}
          className="flex cursor-default items-center gap-2 rounded-sm px-2 py-1 text-sm hover:bg-hover aria-selected:bg-raised"
        >
          <span className="min-w-0 flex-1 truncate" title={suggestion.name}>{suggestion.name}</span>
          <span className="shrink-0 text-xs text-ink-muted">{suggestion.hint}</span>
        </div>
      ))}
    </div>
  );
}
