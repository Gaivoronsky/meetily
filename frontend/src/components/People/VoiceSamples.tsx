import React, { memo, useCallback, useEffect, useId, useRef, useState } from 'react';
import Link from 'next/link';
import { Loader2, Plus, Trash2 } from 'lucide-react';
import { toast } from 'sonner';
import { ConfirmationModal } from '@/components/ConfirmationModel/confirmation-modal';
import { Button } from '@/components/ui/button';
import { useSingleAnswer } from '@/hooks/useSingleAnswer';
import { useAboutVoices } from '@/hooks/useVoices';
import { asMessage } from '@/lib/messages';
import type { Person } from '@/lib/people';
import { startInWords } from '@/lib/time';
import { errorText } from '@/lib/utils';
import { MOST_SAMPLES, type VoiceSample, VoicesAPI } from '@/lib/voices';
import { PendingLine, SampleMeetings, titleOf, useNewSample } from './SampleMeetings';
import { PlayButton, useSamplePlayer } from './SamplePlayer';

/** What was said is the main thing of the page, and it is below */
const SAMPLES_AT_ONCE = 3;

/** For a sentence: two meetings can have the same title */
const nameOf = (sample: VoiceSample) => `${titleOf(sample)}${sample.date ? `, ${startInWords(sample.date)}` : ''}`;

/** The samples of a person. The page has them, because it has to know when they are there */
export function useSamples(personId: string) {
  return useAboutVoices(useCallback(() => VoicesAPI.samples(personId), [personId]));
}

/**
 * Asks before a sample is deleted. `question` has to be rendered. `samples` is null while they are not known. `onGone`: the
 * question is closed, and the button that has asked it is gone with its sample.
 */
function useDeleteSample(samples: VoiceSample[] | null, { name }: Person, onGone: () => void) {
  /**
   * Stays when it is closed: it can still be read while it fades out. The number is another one each time. `wasLast`: there
   * was no other sample when it was asked
   */
  const [asked, setAsked] = useState<{ number: number; sample: VoiceSample; wasLast: boolean; isOpen: boolean; isDeleted: boolean } | null>(null);
  const { isBusy, answer } = useSingleAnswer();
  // The samples can come a moment after the answer
  const isGone = asked?.isDeleted || (samples !== null && !samples.some(({ id }) => id === asked?.sample.id));
  const isOpen = asked !== null && asked.isOpen && !isGone;
  /** Also after it is deleted */
  const isLast = samples ? samples.every(({ id }) => id === asked?.sample.id) : asked?.wasLast;

  const close = (isDeleted = false) => setAsked((now) => (now && now.number === asked?.number ? { ...now, isOpen: false, isDeleted } : now));
  const remove = async () => {
    if (!isOpen) return;
    const isDone = await answer(asked.number, async () => {
      try {
        await VoicesAPI.remove(asked.sample.id);
        return true;
      } catch (reason) {
        toast.error(...asMessage(errorText(reason)));
        return false;
      }
    });
    if (isDone) close(true);
  };

  const ask = (sample: VoiceSample) => setAsked((last) => ({ number: (last?.number ?? 0) + 1, sample, wasLast: samples?.length === 1, isOpen: true, isDeleted: false }));
  const question = asked && (
    <ConfirmationModal
      isOpen={isOpen} isBusy={isBusy} onCancel={() => close()} onConfirm={() => void remove()}
      onCloseAutoFocus={(event) => {
        if (!isGone) return;
        event.preventDefault();
        onGone();
      }}
      text={`Delete the sample from “${titleOf(asked.sample)}”${asked.sample.date ? ` (${startInWords(asked.sample.date)})` : ''}?${isLast ? ` Tandem will not recognize ${name} any more.` : ''} This cannot be undone.`}
    />
  );
  return { ask, question };
}

interface SampleRowProps {
  sample: VoiceSample;
  /** The button that plays it */
  children: React.ReactNode;
  onDelete: () => void;
}

function SampleRow({ sample, children, onDelete }: SampleRowProps) {
  const { meeting_id: meetingId, date } = sample;
  const title = titleOf(sample);
  const about = (
    <>
      <span title={title} className="min-w-0 flex-1 truncate text-ink">{title}</span>
      <span className="shrink-0 text-ctl tabular-nums text-ink-muted">{startInWords(date)}</span>
    </>
  );
  const look = 'flex min-w-0 flex-1 items-center gap-4 self-stretch rounded-card px-2';
  return (
    <li className="group flex min-h-[46px] items-center pl-2 pr-3 hover:bg-hover">
      {children}
      {/* A sample stays when its meeting is deleted */}
      {meetingId === null ? <div className={look}>{about}</div> : (
        <Link href={`/meeting-details?id=${meetingId}&from=person`} className={`${look} ring-inset ring-ring focus-visible:outline-none focus-visible:ring-2`}>{about}</Link>
      )}
      <Button
        variant="ghost" size="icon" title="Delete" aria-label={`Delete the sample from ${nameOf(sample)}`} onClick={onDelete}
        className="opacity-0 focus-visible:opacity-100 group-hover:opacity-100"
      >
        <Trash2 />
      </Button>
    </li>
  );
}

/** Three of them, and all only if the user wants them */
function SampleList({ samples, onDelete }: { samples: VoiceSample[]; onDelete: (sample: VoiceSample) => void }) {
  const [areAllShown, setAreAllShown] = useState(false);
  const shown = areAllShown ? samples : samples.slice(0, SAMPLES_AT_ONCE);
  const { sound, playerOf } = useSamplePlayer(shown.map(({ id }) => id), true);
  const listRef = useRef<HTMLUListElement>(null);
  useEffect(() => {
    // The button that had it is gone
    if (areAllShown) listRef.current?.children[SAMPLES_AT_ONCE]?.querySelector<HTMLElement>('a, button:enabled')?.focus();
  }, [areAllShown]);

  return (
    <div className="overflow-hidden rounded-card border border-line bg-card">
      <ul ref={listRef} aria-label="Samples" className="[&>*+*]:border-t">
        {shown.map((sample) => (
          <SampleRow key={sample.id} sample={sample} onDelete={() => onDelete(sample)}>
            <PlayButton what={`the sample from ${nameOf(sample)}`} {...playerOf(sample.id)} />
          </SampleRow>
        ))}
      </ul>
      {shown.length < samples.length && (
        <div className="border-t px-2 py-1.5"><Button variant="ghost" size="sm" onClick={() => setAreAllShown(true)}>Show all {samples.length}</Button></div>
      )}
      {sound}
    </div>
  );
}

interface VoiceSamplesProps extends ReturnType<typeof useSamples> {
  person: Person;
}

/** The voice of a person: what Tandem recognizes it by. Typing in the search of the page does not draw it. */
export const VoiceSamples = memo(function VoiceSamples({ person, found: samples, error, reload }: VoiceSamplesProps) {
  const [isAdding, setIsAdding] = useState(false);
  const addRef = useRef<HTMLButtonElement>(null);
  /** The list of meetings */
  const listRef = useRef<HTMLDivElement>(null);
  /** The list had the focus last. It still says so if the row with the focus goes: React gives no blur then */
  const hadFocus = useRef(false);
  useEffect(() => { if (!isAdding) hadFocus.current = false; }, [isAdding]);
  const newSample = useNewSample(person, () => {
    const { activeElement, body } = document;
    const hasFocus = listRef.current?.contains(activeElement) || (hadFocus.current && activeElement === body);
    // The user can be somewhere else on the page by now
    if (hasFocus) addRef.current?.focus({ preventScroll: true });
    setIsAdding(false);
  });
  // Not in the list, which goes with the last sample
  const { ask, question } = useDeleteSample(samples, person, () => addRef.current?.focus());
  const headingId = useId();
  return (
    <section aria-labelledby={headingId} className="mx-auto mb-5 max-w-[720px] space-y-2">
      <div className="ml-1 flex items-center justify-between gap-3">
        <h2 id={headingId} className="text-sm font-medium text-ink">Voice</h2>
        <Button ref={addRef} variant="ghost" size="sm" aria-expanded={isAdding} onClick={() => setIsAdding(!isAdding)}>
          {newSample.working.length > 0 ? <Loader2 className="animate-spin" /> : <Plus />} Add a sample
        </Button>
      </div>
      {isAdding && (
        <div
          ref={listRef} className="mx-1" onFocus={() => { hadFocus.current = true; }}
          // If another app comes in front, there is a blur too, but the row still has the focus on this page
          onBlur={({ target }) => { if (target !== document.activeElement) hadFocus.current = false; }}
        >
          <SampleMeetings person={person} isFull={(samples?.length ?? 0) >= MOST_SAMPLES} {...newSample} />
        </div>
      )}
      {samples && samples.length > 0 ? <SampleList samples={samples} onDelete={ask} /> : (
        <div className="mx-1">
          {samples ? <p className="text-ink-muted">Tandem does not know this voice yet.</p> : <PendingLine what="samples" error={error} reload={reload} />}
        </div>
      )}
      {question}
    </section>
  );
});
