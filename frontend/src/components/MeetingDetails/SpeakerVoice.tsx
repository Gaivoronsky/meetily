import React, { useId } from 'react';
import { Button } from '@/components/ui/button';
import { isPerson } from '@/lib/people';
import { askFirst, OLDEST_GOES, questionOf, type Reply, type VoiceAnswer, yesRemembers } from '@/lib/voices';

// The parts of the window of a speaker that are about the voice. Only one of them is there: both remember it.

interface VoiceQuestionProps {
  answer: VoiceAnswer;
  /** Why Yes does not remember the voice. Null if it does */
  problem: string | null;
  /** The person has so many samples that the oldest one goes then */
  isFull: boolean;
  onReply: (reply: Reply) => void;
}

/** Whom Tandem has recognized, or about whom it asks */
export function VoiceQuestion({ answer, problem, isFull, onReply }: VoiceQuestionProps) {
  const { name, state } = answer;
  const [joinId, hintId] = [useId(), useId()];
  /** What the user says, and the IDs of the texts about it */
  const replies: Array<[Reply, string, string?]> = [
    state === 'also' ? ['both', `Yes, both are ${name}`, `${joinId} ${hintId}`] : ['yes', `Yes, it is ${name}`, hintId],
    ['no', state === 'named' ? `Not ${name}` : 'No'],
  ];
  return (
    <div role="group" aria-label={state === 'named' ? 'Recognized by voice' : questionOf(answer)} className="space-y-1">
      <div className="flex flex-wrap gap-1">
        {replies.map(([reply, text, about]) => (
          <Button key={reply} type="button" size="sm" variant="outline" className="max-w-full" title={text} aria-describedby={about} onClick={() => onReply(reply)}>
            <span className="truncate">{text}</span>
          </Button>
        ))}
      </div>
      <div className="text-xs text-ink-muted">
        {state === 'also' && <p id={joinId}>Both become one speaker, and this cannot be undone.</p>}
        <p id={hintId} className="[overflow-wrap:anywhere]">{problem ?? yesRemembers(name)}{!problem && isFull && OLDEST_GOES}</p>
      </div>
    </div>
  );
}

interface RememberVoiceProps {
  isOn: boolean;
  /** What is typed */
  name: string;
  /** Why it cannot be chosen */
  problem: string | null;
  /** Like in `VoiceQuestionProps` */
  isFull: boolean;
  onChange: (isOn: boolean) => void;
}

/** What has to be known before a voice is saved, or what is missing: a voice always belongs to a person. */
function aboutVoice(name: string): string {
  if (name === '') return 'Give a name and ask the person first. The voice stays on this computer.';
  return isPerson(name) ? askFirst(name) : 'A voice needs the name of a person, for example your own.';
}

export function RememberVoice({ isOn, name, problem, isFull, onChange }: RememberVoiceProps) {
  const aboutId = useId();
  return (
    <div className="space-y-0.5">
      <label className="flex w-fit items-center gap-2 text-sm has-[:disabled]:opacity-40">
        <input
          type="checkbox" checked={isOn} disabled={problem !== null} aria-describedby={aboutId} onChange={(event) => onChange(event.target.checked)}
          className="size-4 shrink-0 accent-brand-bright focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        />
        Remember this voice
      </label>
      <p id={aboutId} className="text-xs text-ink-muted [overflow-wrap:anywhere]">{problem ?? aboutVoice(name)}{!problem && isFull && OLDEST_GOES}</p>
    </div>
  );
}
