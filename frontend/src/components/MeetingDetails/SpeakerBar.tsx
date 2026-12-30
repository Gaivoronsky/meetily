import React, { useEffect, useId, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { useSingleAnswer } from '@/hooks/useSingleAnswer';
import { isPerson, isSameName, meetingsInWords, personNamed, type Person, type Who } from '@/lib/people';
import { type MeetingSpeaker, speakerColor, speakerName } from '@/lib/speakers';
import { formatDuration } from '@/lib/time';
import { cn } from '@/lib/utils';

interface SpeakerBarProps {
  speakers: MeetingSpeaker[];
  /** Who was invited, as the calendar says. Dictations have nobody */
  attendees?: string[];
  /** Of all meetings. Missing until they are loaded, and in dictations, where a name is only text */
  people?: Person[];
  /** This and the other two say whether it worked */
  onName: (key: string, who: Who) => Promise<boolean>;
  /** In all meetings. Only needed with `people` */
  onRenamePerson?: (id: string, name: string) => Promise<boolean>;
  onMerge: (fromKey: string, intoKey: string) => Promise<boolean>;
  className?: string;
}

/** The speakers of a meeting or a dictation. Selecting one lets the user name it or merge it with another. */
export function SpeakerBar({ speakers, className, ...rest }: SpeakerBarProps) {
  if (speakers.length === 0) return null;
  return (
    <div role="group" aria-label="Speakers" className={cn('flex max-h-28 shrink-0 flex-wrap gap-1.5 overflow-y-auto px-[var(--transcript-side,20px)] pb-1 pt-0.5', className)}>
      {speakers.map((speaker) => <SpeakerLabel key={speaker.key} speaker={speaker} speakers={speakers} {...rest} />)}
    </div>
  );
}

/** A speaker, and the window that it opens */
function SpeakerLabel({ speaker, speakers, attendees = [], people, onName, onRenamePerson, onMerge }: Omit<SpeakerBarProps, 'className'> & { speaker: MeetingSpeaker }) {
  /** Another number for each opening: it has an editor of its own, and an answer that comes late closes no later one */
  const [{ number, isOpen }, setOpening] = useState({ number: 0, isOpen: false });
  const { isBusy, answer } = useSingleAnswer();
  const close = () => setOpening((now) => (now.number === number ? { number, isOpen: false } : now));
  /** What did not work can be tried again, with what was typed */
  const run = async (work: () => Promise<boolean>) => {
    if (isOpen && await answer(number, work)) close();
  };

  return (
    <Popover open={isOpen} onOpenChange={(open) => setOpening((last) => ({ number: last.number + (open ? 1 : 0), isOpen: open }))}>
      <PopoverTrigger asChild>
        <button
          type="button"
          className="flex max-w-full items-center gap-1.5 rounded-lg px-2 py-1 text-xs hover:brightness-125 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          style={{ backgroundColor: `color-mix(in srgb, ${speakerColor(speaker.key)} 14%, transparent)` }}
          title={`${speakerName(speaker.key, speakers)}: rename or merge`}
        >
          <span className="truncate font-semibold" style={{ color: speakerColor(speaker.key) }}>
            {speakerName(speaker.key, speakers)}
          </span>
          {speaker.seconds > 0 && <span className="tabular-nums text-ink-muted">{formatDuration(speaker.seconds)}</span>}
        </button>
      </PopoverTrigger>
      <PopoverContent align="start" className="space-y-3">
        <SpeakerEditor
          key={number}
          isBusy={isBusy}
          speaker={speaker}
          speakers={speakers}
          attendees={attendees}
          people={people}
          onName={(who) => void run(() => onName(speaker.key, who))}
          onRenamePerson={(id, name) => { if (onRenamePerson) void run(() => onRenamePerson(id, name)); }}
          onMerge={(intoKey) => void run(() => onMerge(speaker.key, intoKey))}
          onClose={close}
        />
      </PopoverContent>
    </Popover>
  );
}

/** More would be no help */
const MOST_PEOPLE = 6;

interface Suggestion {
  /** Of the person, or the name of somebody who is none yet */
  id: string;
  name: string;
  hint: string;
  isKnown: boolean;
}

/**
 * People whose name has the typed letters, and then the invited who are nobody yet. As long as the name is the one from
 * before: who else has it, and who was invited.
 */
function suggestionsFor(name: string, isTyped: boolean, { speakers, attendees, people = [] }: Pick<SpeakerEditorProps, 'speakers' | 'attendees' | 'people'>): Suggestion[] {
  const fits = (other: string) => !isTyped || other.toLowerCase().includes(name.toLowerCase());
  const isHere = ({ id }: Person) => speakers.some(({ person_id }) => person_id === id);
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

interface SpeakerEditorProps {
  /** The answer of this window, or of an earlier one for this speaker, is still on its way */
  isBusy: boolean;
  speaker: MeetingSpeaker;
  speakers: MeetingSpeaker[];
  attendees: string[];
  people?: Person[];
  onName: (who: Who) => void;
  onRenamePerson: (id: string, name: string) => void;
  onMerge: (intoKey: string) => void;
  onClose: () => void;
}

export function SpeakerEditor({ isBusy, speaker, speakers, attendees, people, onName, onRenamePerson, onMerge, onClose }: SpeakerEditorProps) {
  const [text, setText] = useState(speaker.name ?? '');
  /** ID of the suggestion that the arrow keys have reached */
  const [chosen, setChosen] = useState<string | null>(null);
  /** The name was saved, but with a person it can mean two things */
  const [isUnclear, setIsUnclear] = useState(false);
  const listId = useId();

  const name = text.trim();
  const before = speaker.name?.trim() ?? '';
  const others = speakers.filter(({ key }) => key !== speaker.key);
  const here = others.flatMap(({ key, name, person_id: id }) => (name && id ? [{ key, id, name: name.trim() }] : []));
  /** Like Rust, which takes somebody of this meeting before all others */
  const findPerson = (wanted: string) => personNamed(wanted, [...here, ...(people ?? [])]);
  const found = findPerson(name);
  const person = people?.find(({ id }) => id === speaker.person_id);
  // The person can be gone meanwhile
  const isAsking = isUnclear && person !== undefined;
  /** The same person as another speaker, for example after the meeting was continued */
  const twin = here.find(({ id }) => id === speaker.person_id);
  const rest = others.filter(({ key }) => key !== twin?.key);
  /** The speaker who gets everything if this name is saved. One that was not changed joins nobody */
  const joined = isSameName(name, before) ? undefined : here.find(({ id }) => id === found?.id && id !== speaker.person_id);
  const offered = suggestionsFor(name, name !== '' && name !== before, { speakers, attendees, people });
  // Whoever has this name with other capitals does not have to be made again
  const suggestions = isAsking ? offered.filter((other) => other.isKnown && isSameName(other.name, name)) : offered;
  const chosenIndex = suggestions.findIndex(({ id }) => id === chosen);

  const save = (wanted: string) => {
    // Only text, for example after the person was deleted: saved again, it is somebody
    const isOnlyText = people !== undefined && !speaker.person_id && isPerson(wanted);
    if (wanted === before && !isOnlyText) return onClose();
    // With other capitals it is still this person, and only a new name for all meetings corrects them
    if (person && isPerson(wanted) && (!findPerson(wanted) || isSameName(wanted, person.name))) return setIsUnclear(true);
    onName(wanted ? { kind: 'name', name: wanted } : { kind: 'nobody' });
  };
  const take = ({ id, name: wanted, isKnown }: Suggestion) => {
    if (isKnown) return onName({ kind: 'person', id });
    setText(wanted);
    save(wanted.trim());
  };
  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.nativeEvent.isComposing) return;
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (!step || suggestions.length === 0) return;
    event.preventDefault();
    // Above the first one is the field again
    setChosen(suggestions[Math.min(chosenIndex + step, suggestions.length - 1)]?.id ?? null);
  };

  return (
    <>
      {twin && (
        <div className="space-y-1">
          <p className="text-xs text-ink-muted [overflow-wrap:anywhere]">{`Another speaker is ${twin.name} too. Putting both together cannot be undone.`}</p>
          <Button type="button" size="sm" variant="outline" onClick={() => onMerge(twin.key)}>Put both together</Button>
        </div>
      )}
      <form
        className="flex gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          if (chosenIndex >= 0) take(suggestions[chosenIndex]);
          else save(name);
        }}
      >
        <Input
          autoFocus
          value={text}
          onChange={(event) => {
            setText(event.target.value);
            setChosen(null);
            setIsUnclear(false);
          }}
          onKeyDown={onKeyDown}
          placeholder={speakerName(speaker.key, [])}
          aria-label="Speaker name"
          role="combobox"
          aria-autocomplete="list"
          aria-expanded={suggestions.length > 0}
          aria-controls={suggestions.length > 0 ? listId : undefined}
          aria-activedescendant={chosenIndex >= 0 ? `${listId}-${chosenIndex}` : undefined}
          maxLength={80}
        />
        <Button type="submit" disabled={isBusy}>Save</Button>
      </form>
      {joined && chosenIndex < 0 && <p role="status" className="text-xs text-warn-ink [overflow-wrap:anywhere]">{`${joined.name} is in this meeting already. Both become one speaker, and this cannot be undone.`}</p>}
      {suggestions.length > 0 && <SuggestionList id={listId} suggestions={suggestions} chosenIndex={chosenIndex} onTake={take} />}
      {isAsking ? (
        <div className="space-y-2 text-xs [overflow-wrap:anywhere]">
          <p role="alert">{`${person.name} is in ${meetingsInWords(person.meetings)}. Is ${name} the right name, or somebody else?`}</p>
          <div className="flex flex-wrap gap-1">
            <Button type="button" size="sm" variant="outline" onClick={() => onRenamePerson(person.id, name)}>Rename everywhere</Button>
            <Button type="button" size="sm" variant="outline" onClick={() => onName({ kind: 'new', name })}>Somebody else</Button>
          </div>
          <p className="text-ink-muted">Summaries that are written already keep the old name.</p>
        </div>
      ) : (
        <>
          {people && found && (
            <Button type="button" size="sm" variant="outline" className="max-w-full" title={name} onClick={() => onName({ kind: 'new', name })}>
              <span className="truncate">{`Another person called ${name}`}</span>
            </Button>
          )}
          {rest.length > 0 && (
            <div className="space-y-1">
              <p className="text-xs text-ink-muted">Same person as:</p>
              <div className="flex flex-wrap gap-1">
                {rest.map(({ key }) => (
                  <Button key={key} type="button" size="sm" variant="outline" className="max-w-full" title={speakerName(key, speakers)} onClick={() => onMerge(key)}>
                    <span className="truncate">{speakerName(key, speakers)}</span>
                  </Button>
                ))}
              </div>
            </div>
          )}
        </>
      )}
    </>
  );
}

interface SuggestionListProps {
  id: string;
  suggestions: Suggestion[];
  /** -1 for none */
  chosenIndex: number;
  onTake: (suggestion: Suggestion) => void;
}

/** The focus stays in the field, which tells screen readers what the arrow keys have chosen. */
function SuggestionList({ id: listId, suggestions, chosenIndex, onTake }: SuggestionListProps) {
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
