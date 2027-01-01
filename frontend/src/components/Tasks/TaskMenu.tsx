import React, { useEffect, useRef, useState } from 'react';
import { Check, ListPlus, MoreHorizontal, Trash2, UserRound, UserRoundPlus } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Command, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from '@/components/ui/command';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Popover, PopoverAnchor, PopoverContent } from '@/components/ui/popover';
import { usePlatform } from '@/hooks/usePlatform';
import { findPeople, isSameName, PeopleAPI, type Person, personInWords } from '@/lib/people';
import { speakerName, SpeakersAPI } from '@/lib/speakers';
import { type Task, TasksAPI, type WhoseTask } from '@/lib/tasks';
import { changeTask, removeTask } from './taskActions';

/** More would be no help: the search finds the others */
const MOST_PEOPLE = 6;

interface Somebody {
  name: string;
  whose: WhoseTask;
}

/** The others who spoke in the meeting of a task. "You" is "Mine" in the menu */
async function speakersOf({ meeting }: Task): Promise<Somebody[]> {
  if (!meeting) return [];
  const speakers = await SpeakersAPI.list(meeting.id);
  return speakers
    .map(({ key, person_id: id }) => ({ name: speakerName(key, speakers), id }))
    .filter(({ name }) => !isSameName(name, 'You'))
    .map(({ name, id }) => ({ name, whose: id ? { kind: 'person', id } : { kind: 'name', name } }));
}

/** Whom a task is given to: somebody of its meeting, somebody else, or a name that is typed */
function OwnerPicker({ task, onPick }: { task: Task; onPick: (whose: WhoseTask) => void }) {
  const [text, setText] = useState('');
  const [speakers, setSpeakers] = useState<Somebody[]>([]);
  const [people, setPeople] = useState<Person[]>([]);
  useEffect(() => {
    // A name can be typed without them too
    speakersOf(task).then(setSpeakers).catch((error) => console.error('Failed to load the speakers:', error));
    PeopleAPI.list().then(setPeople).catch((error) => console.error('Failed to load the people:', error));
  }, []);

  const typed = text.trim();
  const isSpeaker = ({ id }: Person) => speakers.some(({ whose }) => whose?.kind === 'person' && whose.id === id);
  const here = speakers.filter(({ name }) => name.toLowerCase().includes(typed.toLowerCase()));
  const others = findPeople(people.filter((person) => !isSpeaker(person)), typed).slice(0, MOST_PEOPLE);
  const isKnown = [...here, ...others].some(({ name }) => isSameName(name, typed));
  return (
    // What fits is chosen here
    <Command shouldFilter={false}>
      <CommandInput aria-label="Give the task to" placeholder="Name" value={text} onValueChange={setText} maxLength={80} />
      {/* Always as high, or the window would jump to the other side of its button while one types */}
      <CommandList className="h-52">
        {here.length > 0 && (
          <CommandGroup heading="In this meeting">
            {here.map(({ name, whose }) => (
              <CommandItem key={name} value={`speaker ${name}`} onSelect={() => onPick(whose)}><span title={name} className="truncate">{name}</span></CommandItem>
            ))}
          </CommandGroup>
        )}
        {others.length > 0 && (
          <CommandGroup heading="People">
            {others.map((person) => (
              <CommandItem key={person.id} value={person.id} onSelect={() => onPick({ kind: 'person', id: person.id })}>
                <span title={person.name} className="min-w-0 flex-1 truncate">{person.name}</span>
                <span className="shrink-0 text-xs text-ink-muted">{personInWords(person)}</span>
              </CommandItem>
            ))}
          </CommandGroup>
        )}
        {typed && !isKnown && (
          <CommandGroup>
            <CommandItem value="typed" onSelect={() => onPick({ kind: 'name', name: typed })}><UserRoundPlus /> <span className="truncate">{`Give to “${typed}”`}</span></CommandItem>
          </CommandGroup>
        )}
        <CommandEmpty className="px-3 py-4 text-center text-ink-muted">Type a name</CommandEmpty>
      </CommandList>
    </Command>
  );
}

interface TaskMenuProps {
  task: Task;
  /** With the task as it is after a change */
  show: (task: Task) => void;
}

/** Only while the menu is open, because there are hundreds of rows */
function TaskMenuItems({ task, show, onGive }: TaskMenuProps & { onGive: () => void }) {
  const isMac = usePlatform() === 'macos';
  return (
    <>
      {!task.owner?.is_user && (
        <DropdownMenuItem onSelect={() => void changeTask(TasksAPI.change(task.id, { owner: { kind: 'user' } }), show)}><UserRound /> Mine</DropdownMenuItem>
      )}
      <DropdownMenuItem onSelect={onGive}><UserRoundPlus /> Give to...</DropdownMenuItem>
      {isMac && (task.is_in_reminders
        ? <DropdownMenuItem disabled><Check /> In Reminders</DropdownMenuItem>
        : <DropdownMenuItem onSelect={() => void changeTask(TasksAPI.addToReminders(task.id), show)}><ListPlus /> Add to Reminders</DropdownMenuItem>)}
      <DropdownMenuItem onSelect={() => void removeTask(task, show)} className="text-danger-ink focus:bg-danger-soft focus:text-danger-ink"><Trash2 /> Remove</DropdownMenuItem>
    </>
  );
}

export function TaskMenu({ task, show }: TaskMenuProps) {
  const [isGiving, setIsGiving] = useState(false);
  /** The window comes after the menu has given the focus back, or it would close with that */
  const wantsToGive = useRef(false);
  const button = useRef<HTMLButtonElement>(null);
  return (
    <Popover open={isGiving} onOpenChange={setIsGiving}>
      {/* Not modal: a modal menu keeps the page blocked while the window opens */}
      <DropdownMenu modal={false}>
        <PopoverAnchor asChild>
          <DropdownMenuTrigger asChild>
            <Button
              ref={button} variant="ghost" size="icon" title="More actions" aria-label={`More actions for ${task.text}`} {...(isGiving && { 'data-state': 'open' })}
              className="-my-[5px] opacity-0 group-hover:opacity-100 group-has-[:focus-visible]:opacity-100 data-[state=open]:opacity-100"
            >
              <MoreHorizontal />
            </Button>
          </DropdownMenuTrigger>
        </PopoverAnchor>
        <DropdownMenuContent
          align="end"
          onCloseAutoFocus={(event) => {
            if (!wantsToGive.current) return;
            wantsToGive.current = false;
            event.preventDefault();
            setIsGiving(true);
          }}
        >
          <TaskMenuItems task={task} show={show} onGive={() => { wantsToGive.current = true; }} />
        </DropdownMenuContent>
      </DropdownMenu>
      <PopoverContent
        align="end" aria-label="Give the task to" className="w-64 p-0"
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          // Not if the user has clicked elsewhere
          if (document.activeElement === document.body) button.current?.focus();
        }}
      >
        <OwnerPicker
          task={task}
          onPick={(owner) => {
            setIsGiving(false);
            void changeTask(TasksAPI.change(task.id, { owner }), show);
          }}
        />
      </PopoverContent>
    </Popover>
  );
}
