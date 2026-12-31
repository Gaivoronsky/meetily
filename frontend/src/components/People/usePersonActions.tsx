import React, { useCallback, useRef, useState } from 'react';
import { Merge, Pencil, Trash2 } from 'lucide-react';
import { ConfirmationModal } from '@/components/ConfirmationModel/confirmation-modal';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import type { usePeople } from '@/hooks/usePeople';
import { useSingleAnswer } from '@/hooks/useSingleAnswer';
import { PeopleAPI, type Person } from '@/lib/people';
import type { KnownVoice } from '@/lib/voices';
import { RenamePersonDialog, SamePersonDialog } from './PersonDialogs';

type Kind = 'rename' | 'merge' | 'delete';

/** What a dialog asks */
interface Question {
  /** Another one each time, also for the same person */
  number: number;
  kind: Kind;
  person: Person;
  /** When it was asked: the samples go before the question has faded out */
  hadVoice: boolean;
  isOpen: boolean;
}

interface PersonActionsProps extends Pick<ReturnType<typeof usePeople>, 'people' | 'change'> {
  /** Null if they are not known */
  voices: KnownVoice[] | null;
}

/** Rename a person, put two together or delete one. `dialogs` has to be rendered. */
export function usePersonActions({ people, voices, change }: PersonActionsProps) {
  /** Stays when it is closed: it can still be read while it fades out */
  const [question, setQuestion] = useState<Question | null>(null);
  const { isBusy, answer } = useSingleAnswer();
  const successors = useRef(new Map<string, string>());

  const hasVoice = useCallback(({ id }: Person) => voices?.some(({ person_id }) => person_id === id) ?? false, [voices]);
  /** The same function until the voices change, for the rows of the list */
  const ask = useCallback((kind: Kind, person: Person) => (
    setQuestion((last) => ({ number: (last?.number ?? 0) + 1, kind, person, hadVoice: hasVoice(person), isOpen: true }))
  ), [hasVoice]);
  /** Not the next one: an answer can come late */
  const close = () => setQuestion((now) => (now && now.number === question?.number ? { ...now, isOpen: false } : now));
  // There is nothing to ask about somebody who is gone
  const isOpen = question !== null && question.isOpen && (!people || people.some(({ id }) => id === question.person.id));

  /** What did not work can be tried again */
  const run = async (work: () => Promise<Person[]>) => {
    if (isOpen && await answer(question.number, () => change(work()))) close();
  };
  const merge = (from: Person, into: Person) => run(async () => {
    const changed = await PeopleAPI.merge(from.id, into.id);
    successors.current.set(from.id, into.id);
    return changed;
  });

  let dialogs: React.ReactNode = null;
  if (question) {
    const { number, kind, person, hadVoice } = question;
    const props = { isOpen, isBusy, person, others: (people ?? []).filter(({ id }) => id !== person.id), onClose: close };
    dialogs = {
      rename: <RenamePersonDialog key={number} {...props} onSave={(name) => void run(() => PeopleAPI.rename(person.id, name))} />,
      merge: <SamePersonDialog key={number} {...props} hasVoice={hasVoice} onMerge={(into) => void merge(person, into)} />,
      delete: (
        <ConfirmationModal
          isOpen={isOpen} isBusy={isBusy} onCancel={close} onConfirm={() => void run(() => PeopleAPI.remove(person.id))}
          text={`Delete “${person.name}” from the people? The name stays in the meetings.${hadVoice || hasVoice(person) ? ' The samples of the voice are deleted too.' : ''} This cannot be undone.`}
        />
      ),
    }[kind];
  }

  /** ID of the person whom somebody has become. Known before the person is gone from the list */
  const successorOf = (id: string) => successors.current.get(id);

  return { ask, successorOf, dialogs };
}

export interface PersonMenuProps {
  person: Person;
  onAsk: (kind: Kind, person: Person) => void;
  /** The button that opens it */
  children: React.ReactNode;
}

export function PersonMenu({ person, onAsk, children }: PersonMenuProps) {
  return (
    // Not modal: a modal menu keeps the page blocked while it opens the dialog
    <DropdownMenu modal={false}>
      <DropdownMenuTrigger asChild>{children}</DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuItem onSelect={() => onAsk('rename', person)}><Pencil /> Rename</DropdownMenuItem>
        <DropdownMenuItem onSelect={() => onAsk('merge', person)}><Merge /> Same person as...</DropdownMenuItem>
        <DropdownMenuItem onSelect={() => onAsk('delete', person)} className="text-danger-ink focus:bg-danger-soft focus:text-danger-ink"><Trash2 /> Delete</DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
