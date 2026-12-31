import React, { useEffect, useId, useRef, useState } from 'react';
import { AudioLines } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { useSingleAnswer } from '@/hooks/useSingleAnswer';
import { isPerson, isSameName, meetingsInWords, type Person, type Who } from '@/lib/people';
import { type MeetingSpeaker, speakerColor, speakerName } from '@/lib/speakers';
import { formatDuration } from '@/lib/time';
import { cn } from '@/lib/utils';
import { othersHere, personMeant, questionOf, type Reply, shownAnswer, type Somebody, type VoiceActions, type VoiceAnswer, whyNotRemembered } from '@/lib/voices';
import { type Suggestion, SuggestionList, suggestionsFor } from './SpeakerSuggestions';
import { RememberVoice, VoiceQuestion } from './SpeakerVoice';

interface SpeakerBarProps {
  speakers: MeetingSpeaker[];
  /** Who was invited, as the calendar says. Dictations have nobody */
  attendees?: string[];
  /** Of all meetings. Missing until they are loaded, and in dictations, where a name is only text */
  people?: Person[];
  /**
   * What Tandem says about the voices. Missing as long as that is not known, see `areAnswersLoading`. This and `voices` are
   * missing in dictations
   */
  answers?: VoiceAnswer[];
  voices?: VoiceActions;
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
function SpeakerLabel({ speaker, speakers, attendees = [], people, answers, voices, onName, onRenamePerson, onMerge }: Omit<SpeakerBarProps, 'className'> & { speaker: MeetingSpeaker }) {
  /** Another number for each opening: it has an editor of its own, and an answer that comes late closes no later one */
  const [{ number, isOpen }, setOpening] = useState({ number: 0, isOpen: false });
  const { isBusy, answer } = useSingleAnswer();
  const close = () => setOpening((now) => (now.number === number ? { number, isOpen: false } : now));
  const field = useRef<HTMLInputElement>(null);
  /** The opening that the user sees now, also while an answer is on its way. Null while the window is closed */
  const shown = useRef<number | null>(null);
  shown.current = isOpen ? number : null;
  /**
   * What did not work can be tried again, with what was typed. The button that has asked for it can be gone then, so the focus
   * goes into the field. The voice comes after the name, when the window is closed. `person` is whom the user has meant, if
   * that is known.
   */
  const run = async (work: () => Promise<boolean>, remembers = false, person?: Somebody) => {
    if (!isOpen) return;
    const isDone = await answer(number, async () => {
      const hasWorked = await work();
      if (hasWorked) close();
      else if (shown.current === number) field.current?.focus();
      return hasWorked;
    });
    if (isDone && remembers) voices?.remember(speaker.key, person);
  };
  const said = shownAnswer(speaker, answers ?? []);
  const reply = async (personId: string, which: Reply) => (await voices?.answer(speaker.key, personId, which)) ?? false;
  /** A name that is right in all meetings is right here too. So the user confirms it first, if it is from Tandem */
  const rename = async (id: string, name: string) => (
    (said?.state !== 'named' || await reply(id, 'yes')) && (await onRenamePerson?.(id, name) ?? false)
  );
  /** From the answer on it stays as it was, also while the window fades away. Otherwise the next state would flash up in it */
  const content = useRef({ speaker, speakers, attendees, people, answers });
  if (isOpen && !isBusy) content.current = { speaker, speakers, attendees, people, answers };

  return (
    <Popover open={isOpen} onOpenChange={(open) => setOpening((last) => ({ number: last.number + (open ? 1 : 0), isOpen: open }))}>
      <PopoverTrigger asChild>
        <button
          type="button"
          className="flex max-w-full items-center gap-1.5 rounded-lg px-2 py-1 text-xs hover:brightness-125 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          style={{ backgroundColor: `color-mix(in srgb, ${speakerColor(speaker.key)} 14%, transparent)` }}
          title={`${speakerName(speaker.key, speakers)}: rename or merge`}
        >
          <span className="truncate">
            <span className="font-semibold" style={{ color: speakerColor(speaker.key) }}>{speakerName(speaker.key, speakers)}</span>
            {said && said.state !== 'named' && <span className="text-ink-muted">{` · ${questionOf(said)}`}</span>}
          </span>
          {said?.state === 'named' && (
            <span role="img" aria-label="Recognized by voice" title="Recognized by voice" className="shrink-0 text-ink-muted"><AudioLines aria-hidden="true" className="size-3" /></span>
          )}
          {speaker.seconds > 0 && <span className="tabular-nums text-ink-muted">{formatDuration(speaker.seconds)}</span>}
        </button>
      </PopoverTrigger>
      {/* The padding while scrolling keeps the focus ring of what the keyboard reaches away from the edge */}
      <PopoverContent align="start" className="max-h-[var(--radix-popover-content-available-height)] scroll-p-3 space-y-3 overflow-y-auto">
        <SpeakerEditor
          key={number}
          {...content.current}
          field={field}
          isBusy={isBusy}
          voices={voices}
          onName={(who, remembers, person) => void run(() => onName(speaker.key, who), remembers, person)}
          onRenamePerson={(id, name, remembers) => void run(() => rename(id, name), remembers, { id, name })}
          onAnswer={({ person_id: id, name }, which, remembers) => void run(() => reply(id, which), remembers, { id, name })}
          onRemember={() => void run(async () => true, true)}
          onMerge={(intoKey) => void run(() => onMerge(speaker.key, intoKey))}
          onClose={close}
        />
      </PopoverContent>
    </Popover>
  );
}

interface SpeakerEditorProps {
  field: React.RefObject<HTMLInputElement>;
  /** The answer of this window, or of an earlier one for this speaker, is still on its way */
  isBusy: boolean;
  speaker: MeetingSpeaker;
  speakers: MeetingSpeaker[];
  attendees: string[];
  people?: Person[];
  /** Like in `SpeakerBarProps` */
  answers?: VoiceAnswer[];
  voices?: VoiceActions;
  /** `person` is whom this means, if somebody is known */
  onName: (who: Who, remembers: boolean, person?: Somebody) => void;
  onRenamePerson: (id: string, name: string, remembers: boolean) => void;
  onAnswer: (answer: VoiceAnswer, reply: Reply, remembers: boolean) => void;
  /** Only the voice: the name stays */
  onRemember: () => void;
  onMerge: (intoKey: string) => void;
  onClose: () => void;
}

export function SpeakerEditor({
  field, isBusy, speaker, speakers, attendees, people, answers = [], voices, onName, onRenamePerson, onAnswer, onRemember, onMerge, onClose,
}: SpeakerEditorProps) {
  const [text, setText] = useState(speaker.name ?? '');
  /** ID of the suggestion that the arrow keys have reached */
  const [chosen, setChosen] = useState<string | null>(null);
  /** The name was saved, but with a person it can mean two things */
  const [isUnclear, setIsUnclear] = useState(false);
  const [isTicked, setIsTicked] = useState(false);
  /** The name was saved before it was known whether the one of before is from Tandem */
  const [isWaiting, setIsWaiting] = useState(false);
  const areAnswersLoading = voices?.areAnswersLoading ?? false;
  const listId = useId();

  const name = text.trim();
  const before = speaker.name?.trim() ?? '';
  const others = speakers.filter(({ key }) => key !== speaker.key);
  const said = shownAnswer(speaker, answers);
  const isGuess = said?.state === 'named';
  const known = othersHere(speaker, speakers, answers);
  /** Whoever is here only by a guess of Tandem does not count: such a speaker loses the name to this one */
  const here = known.filter((other) => !other.isGuess);
  const findPerson = (wanted: string) => personMeant(wanted, speaker, { speakers, people, answers });
  const found = findPerson(name);
  const person = people?.find(({ id }) => id === speaker.person_id);
  // The person can be gone meanwhile, and the name can turn out to be one of Tandem
  const isAsking = isUnclear && person !== undefined && (!isGuess || isSameName(name, person.name));
  /** The same person as another speaker, for example after the meeting was continued */
  const twin = isGuess ? undefined : here.find(({ id }) => id === speaker.person_id);
  const rest = others.filter(({ key }) => key !== twin?.key);
  /** The speaker who gets everything if this name is saved. One that was not changed joins nobody */
  const joined = isSameName(name, before) ? undefined : here.find(({ id }) => id === found?.id && id !== speaker.person_id);
  const offered = suggestionsFor(name, name !== '' && name !== before, {
    speakers, attendees, people, hereIds: [speaker.person_id, ...here.map(({ id }) => id)],
  });
  // Whoever has this name with other capitals does not have to be made again
  const suggestions = isAsking ? offered.filter((other) => other.isKnown && isSameName(other.name, name)) : offered;
  const chosenIndex = suggestions.findIndex(({ id }) => id === chosen);

  /** In place of the checkbox. Another name is an answer too */
  const isAsked = voices !== undefined && said !== undefined && !isAsking && name === before;
  const problem = voices ? whyNotRemembered(voices.hasSound, speaker.seconds) : null;
  // Never by a checkbox that the user does not see
  const remembers = isTicked && !isAsked && problem === null;
  /** Both speakers count if Yes makes one of them */
  const secondsOfYes = known.reduce((sum, { id, seconds }) => (said?.state === 'also' && id === said.person_id ? sum + seconds : sum), speaker.seconds);
  const problemOfYes = voices ? whyNotRemembered(voices.hasSound, secondsOfYes) : null;

  const isFull = (id?: string | null) => id != null && (voices?.isFull(id) ?? false);

  const save = (wanted: string) => {
    if (areAnswersLoading) return setIsWaiting(true);
    // Only text, for example after the person was deleted: saved again, it is somebody
    const isOnlyText = people !== undefined && !speaker.person_id && isPerson(wanted);
    if (wanted === before && !isOnlyText) {
      // Without the voice: whoever only presses Return has not read what Yes does with it
      if (said && isGuess) return onAnswer(said, 'yes', false);
      return remembers && speaker.person_id ? onRemember() : onClose();
    }
    // With other capitals it is still this person, and only a new name for all meetings corrects them. Another name for one
    // that Tandem has given corrects nobody: somebody else speaks here. If nobody can say who has given it, the user is asked
    if (person && isPerson(wanted) && (isSameName(wanted, person.name) || (!isGuess && !findPerson(wanted)))) return setIsUnclear(true);
    onName(wanted ? { kind: 'name', name: wanted } : { kind: 'nobody' }, remembers, findPerson(wanted));
  };
  useEffect(() => {
    if (!isWaiting || areAnswersLoading) return;
    setIsWaiting(false);
    save(name);
  }, [isWaiting, areAnswersLoading]);
  const take = ({ id, name: wanted, isKnown }: Suggestion) => {
    if (isKnown) return onName({ kind: 'person', id }, remembers, { id, name: wanted });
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
          ref={field}
          autoFocus
          value={text}
          onChange={(event) => {
            setText(event.target.value);
            setChosen(null);
            setIsUnclear(false);
            setIsWaiting(false);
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
        <Button type="submit" disabled={isBusy || isWaiting}>Save</Button>
      </form>
      {joined && chosenIndex < 0 && <p role="status" className="text-xs text-warn-ink [overflow-wrap:anywhere]">{`${joined.name} is in this meeting already. Both become one speaker, and this cannot be undone.`}</p>}
      {suggestions.length > 0 && <SuggestionList id={listId} suggestions={suggestions} chosenIndex={chosenIndex} onTake={take} />}
      {isAsked && (
        <VoiceQuestion answer={said} problem={problemOfYes} isFull={isFull(said.person_id)} onReply={(reply) => onAnswer(said, reply, reply !== 'no' && problemOfYes === null)} />
      )}
      {isAsking ? (
        <div className="space-y-2 text-xs [overflow-wrap:anywhere]">
          <p role="alert">{`${person.name} is in ${meetingsInWords(person.meetings)}. Is ${name} the right name, or somebody else?`}</p>
          <div className="flex flex-wrap gap-1">
            <Button type="button" size="sm" variant="outline" onClick={() => onRenamePerson(person.id, name, remembers)}>Rename everywhere</Button>
            <Button type="button" size="sm" variant="outline" onClick={() => onName({ kind: 'new', name }, remembers)}>Somebody else</Button>
          </div>
          <p className="text-ink-muted">Summaries that are written already keep the old name.</p>
        </div>
      ) : people && found && (
        <Button type="button" size="sm" variant="outline" className="max-w-full" title={name} onClick={() => onName({ kind: 'new', name }, remembers)}>
          <span className="truncate">{`Another person called ${name}`}</span>
        </Button>
      )}
      {voices && !isAsked && <RememberVoice isOn={remembers} name={name} problem={problem} isFull={isFull(isAsking ? person.id : found?.id)} onChange={setIsTicked} />}
      {!isAsking && rest.length > 0 && (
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
  );
}
