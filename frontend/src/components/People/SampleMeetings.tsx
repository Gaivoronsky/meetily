import React, { useCallback, useRef, useState } from 'react';
import { Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { useAboutVoices } from '@/hooks/useVoices';
import type { Person } from '@/lib/people';
import { startInWords } from '@/lib/time';
import { askFirst, OLDEST_GOES, rememberVoice, VoicesAPI } from '@/lib/voices';

/** What a meeting without a title is called where it needs a name */
export const titleOf = ({ title }: { title: string }) => title.trim() || 'Untitled meeting';

interface PendingLineProps {
  /** Such as "samples" */
  what: string;
  error: string | null;
  reload: () => void;
}

/** Stands for a short list while it is loaded, or when that failed */
export function PendingLine({ what, error, reload }: PendingLineProps) {
  if (error === null) {
    return (
      // Usually it takes a moment: the text appears only if it takes longer
      <p role="status" className="flex items-center gap-2 text-ink-muted animate-in fade-in fill-mode-both delay-300">
        <Loader2 className="size-3.5 animate-spin" /> Loading {what}...
      </p>
    );
  }
  return (
    <div className="flex items-center gap-2 text-ink-muted">
      <p className="selectable min-w-0 break-words">{error}</p>
      <Button variant="secondary" size="sm" className="shrink-0" onClick={reload}>Try again</Button>
    </div>
  );
}

/**
 * Saves samples of a person, which takes up to half a minute each. `working`: the IDs of the meetings that are listened to.
 * `onDone` is called when a sample is saved and nothing else is working.
 */
export function useNewSample(person: Person, onDone: () => void) {
  const [working, setWorking] = useState<string[]>([]);
  /** The same at once: two clicks can come before the next render */
  const now = useRef(new Set<string>());

  const add = async (meetingId: string) => {
    if (now.current.has(meetingId)) return;
    now.current.add(meetingId);
    setWorking([...now.current]);
    const isSaved = await rememberVoice(meetingId, person);
    now.current.delete(meetingId);
    setWorking([...now.current]);
    if (isSaved && now.current.size === 0) onDone();
  };
  return { working, add };
}

interface SampleMeetingsProps extends ReturnType<typeof useNewSample> {
  person: Person;
  /** Another sample takes the place of the oldest one */
  isFull: boolean;
}

/** The meetings that can give a sample of a person */
export function SampleMeetings({ person: { id, name }, isFull, working, add }: SampleMeetingsProps) {
  const load = useCallback(() => VoicesAPI.meetingsFor(id), [id]);
  const { found: meetings, error, reload } = useAboutVoices(load);

  if (!meetings) return <PendingLine what="meetings" error={error} reload={reload} />;
  if (meetings.length === 0) {
    return <p className="text-ink-muted [overflow-wrap:anywhere]">There is no meeting with a recording of {name} without a sample.</p>;
  }
  return (
    <div className="space-y-1">
      <p className="text-xs text-ink-muted [overflow-wrap:anywhere]">{askFirst(name)}{isFull && OLDEST_GOES}</p>
      <ul aria-label="Meetings for a sample" className="max-h-40 overflow-y-auto rounded-lg border border-line p-1">
        {meetings.map((meeting) => {
          const isWorking = working.includes(meeting.id);
          return (
            <li key={meeting.id}>
              {/* Not disabled while it works, or the keyboard would lose it */}
              <button
                type="button" aria-busy={isWorking} onClick={() => void add(meeting.id)}
                className="flex w-full items-center gap-3 rounded-sm px-2 py-1 text-left ring-inset ring-ring hover:bg-hover focus-visible:outline-none focus-visible:ring-2"
              >
                <span title={titleOf(meeting)} className="min-w-0 flex-1 truncate">{titleOf(meeting)}</span>
                <span className="flex shrink-0 items-center gap-1.5 text-xs tabular-nums text-ink-muted">
                  {isWorking ? <><Loader2 className="size-3 animate-spin" /> Making the sample...</> : startInWords(meeting.started)}
                </span>
              </button>
            </li>
          );
        })}
      </ul>
    </div>
  );
}
