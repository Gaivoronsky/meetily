import React, { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { findPeople, isPerson, isSameName, personInWords, personNamed, type Person } from '@/lib/people';
import { MOST_SAMPLES } from '@/lib/voices';

interface PersonDialogProps {
  /** Not while it fades out */
  isOpen: boolean;
  /** An answer is still on its way, also one to an earlier dialog */
  isBusy: boolean;
  person: Person;
  /** Everybody else */
  others: Person[];
  onClose: () => void;
}

/** Why somebody cannot be called so */
function problemWith(name: string): string | null {
  if (name === '') return 'A person needs a name.';
  return isPerson(name) ? null : `“${name}” cannot be the name of a person.`;
}

export function RenamePersonDialog({ isOpen, isBusy, person, others, onSave, onClose }: PersonDialogProps & { onSave: (name: string) => void }) {
  const [text, setText] = useState(person.name);
  const name = text.trim();
  const problem = problemWith(name);
  const namesake = name === person.name ? undefined : personNamed(name, others);

  const save = (event: React.FormEvent) => {
    event.preventDefault();
    if (problem) return;
    if (name === person.name) onClose();
    else onSave(name);
  };

  return (
    <Dialog open={isOpen} onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent className="max-w-sm">
        <DialogHeader>
          <DialogTitle>Rename person</DialogTitle>
          <DialogDescription>All meetings get the new name. Summaries that are written already keep the old name.</DialogDescription>
        </DialogHeader>
        <form onSubmit={save} className="space-y-4">
          <div className="space-y-2">
            {/* The dialog selects its first field. With autoFocus it would not know where the focus was before */}
            <Input aria-label="Name" value={text} maxLength={80} onChange={(event) => setText(event.target.value)} />
            {(problem || namesake) && (
              <p role="status" className="text-xs text-warn-ink [overflow-wrap:anywhere]">
                {problem ?? `There is another ${namesake?.name} already. If they are one person, choose “Same person as...” instead.`}
              </p>
            )}
          </div>
          <DialogFooter>
            <Button type="button" variant="secondary" onClick={onClose}>Cancel</Button>
            <Button type="submit" disabled={isBusy || problem !== null}>Save</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

interface SamePersonDialogProps extends PersonDialogProps {
  /** Whether there is a sample of the voice of this person */
  hasVoice: (person: Person) => boolean;
  onMerge: (into: Person) => void;
}

/** Finds the other entry of a person. What happens is said before it happens. */
export function SamePersonDialog({ isOpen, isBusy, person, others, hasVoice, onMerge, onClose }: SamePersonDialogProps) {
  const [filter, setFilter] = useState('');
  /** `voices`: how many of the two had samples then. After it is done they are all at one of them */
  const [chosen, setChosen] = useState<{ id: string; voices: number } | null>(null);
  const shown = findPeople(others, filter);
  // Only somebody who can be seen
  const into = shown.find(({ id }) => id === chosen?.id);
  const voicesWith = (other: Person) => [person, other].filter(hasVoice).length;
  const voices = chosen && into ? Math.max(chosen.voices, voicesWith(into)) : 0;

  const merge = (event: React.FormEvent) => {
    event.preventDefault();
    if (into) onMerge(into);
  };

  return (
    <Dialog open={isOpen} onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent className="max-w-sm">
        <DialogHeader>
          <DialogTitle className="[overflow-wrap:anywhere]">{person.name} is the same person as...</DialogTitle>
          <DialogDescription>{person.name} has {personInWords(person)}. The name of the one whom you choose stays.</DialogDescription>
        </DialogHeader>
        <form onSubmit={merge} className="space-y-3">
          <Input aria-label="Find a person" placeholder="Find a person" value={filter} onChange={(event) => setFilter(event.target.value)} />
          {shown.length === 0 ? <p className="py-1.5 text-ink-muted">{others.length === 0 ? 'There is nobody else yet.' : 'Nobody found'}</p> : (
            <div role="radiogroup" aria-label="People" className="max-h-56 overflow-y-auto rounded-lg border border-line p-1">
              {shown.map((other) => (
                <label key={other.id} className="relative flex items-center gap-3 rounded-sm px-2 py-1 hover:bg-hover has-[:checked]:bg-raised has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-inset has-[:focus-visible]:ring-ring">
                  <input type="radio" name="same-person" checked={other.id === chosen?.id} onChange={() => setChosen({ id: other.id, voices: voicesWith(other) })} className="sr-only" />
                  <span title={other.name} className="min-w-0 flex-1 truncate">{other.name}</span>
                  <span className="shrink-0 text-xs tabular-nums text-ink-muted">{personInWords(other)}</span>
                </label>
              ))}
            </div>
          )}
          {into && (
            <p role="status" className="text-ctl text-warn-ink [overflow-wrap:anywhere]">
              {isSameName(person.name, into.name) ? `Both become one person, ${into.name}, in all meetings.` : `${person.name} becomes ${into.name} in all meetings.`}
              {voices > 0 && (voices === 2 ? ` The samples of both voices stay, at most ${MOST_SAMPLES}.` : ' The samples of the voice stay.')} This cannot be undone.
            </p>
          )}
          <DialogFooter>
            <Button type="button" variant="secondary" onClick={onClose}>Cancel</Button>
            <Button type="submit" disabled={isBusy || !into}>Put both together</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
