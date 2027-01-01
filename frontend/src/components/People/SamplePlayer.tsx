import React, { useCallback, useEffect, useRef, useState } from 'react';
import { Loader2, Play, Square } from 'lucide-react';
import { toast } from 'sonner';
import { useIsDictating } from '@/components/Dictation/useLiveDictation';
import { Button } from '@/components/ui/button';
import { RecordingStatus, useRecordingState } from '@/contexts/RecordingStateContext';
import { usePlayer, wavAddress } from '@/hooks/usePlayer';
import { asMessage } from '@/lib/messages';
import { errorText } from '@/lib/utils';
import { VoicesAPI } from '@/lib/voices';

/** Rust gives no more of a sample, or of its beginning */
const [WHOLE, BEGINNING] = [30, 8];
/** Before and after `isRecording` */
const RECORDING = [RecordingStatus.STARTING, RecordingStatus.RECORDING, RecordingStatus.STOPPING];

type SoundState = 'quiet' | 'loading' | 'playing';

interface Chosen {
  /** Of the sample */
  id: string;
  /** Another object with each click, see `usePlayer` */
  from: { second: number };
}

interface SampleSoundProps extends Chosen {
  isWhole: boolean;
  onState: (state: SoundState) => void;
  onFail: (reason: string) => void;
}

/** One sample, with its ID as the key. `usePlayer` draws on every frame, so there is nothing else in here. */
function SampleSound({ id, from, isWhole, onState, onFail }: SampleSoundProps) {
  /** Why Rust has not given the sound */
  const refusal = useRef<string | null>(null);
  const load = async () => {
    try {
      return wavAddress(await VoicesAPI.sound(id, isWhole));
    } catch (reason) {
      refusal.current = errorText(reason);
      throw reason;
    }
  };
  const { isLoading, isPlaying, error, audio } = usePlayer({ load, seconds: isWhole ? WHOLE : BEGINNING, from });
  const state = isPlaying ? 'playing' : isLoading ? 'loading' : 'quiet';
  useEffect(() => { onState(state); }, [state]);
  useEffect(() => { if (error) onFail(refusal.current ?? error); }, [error]);
  return <audio {...audio} />;
}

/** Why nothing can be played now: it would be recorded with the sound of the computer. Null if it can */
function useWhyQuiet(): string | null {
  const { isRecording, status } = useRecordingState();
  const isDictating = useIsDictating();
  if (isRecording || RECORDING.includes(status)) return 'Not while something is recorded';
  return isDictating ? 'Not while a dictation listens' : null;
}

/**
 * The one player of a list of samples. `sound` has to be rendered, and `playerOf` gives a `PlayButton` what it needs.
 * `ids`: the samples that the user can see. One that is gone is not heard any more, and neither is any during a recording
 * or a dictation: then not even its sound is kept, because a key of the keyboard can play it too. `isWhole`: all of a sample
 * is played, for a user who wants to know whether somebody else is in it, and not only enough to know the voice again.
 */
export function useSamplePlayer(ids: string[], isWhole: boolean) {
  const whyQuiet = useWhyQuiet();
  const [chosen, setChosen] = useState<Chosen | null>(null);
  const [state, setState] = useState<SoundState>('quiet');
  const current = chosen && whyQuiet === null && ids.includes(chosen.id) ? chosen : null;
  // Otherwise it would begin by itself when the recording ends
  useEffect(() => { if (chosen && !current) setChosen(null); }, [chosen, current]);

  const fail = (reason: string) => {
    setChosen(null);
    toast.error(...asMessage(reason));
  };
  const heardId = useRef<string | null>(null);
  heardId.current = current && state !== 'quiet' ? current.id : null;
  /** Always the same function, so that a row is drawn again only if something about it has changed */
  const onToggle = useCallback((id: string) => setChosen(heardId.current === id ? null : { id, from: { second: 0 } }), []);
  const playerOf = <Id extends string | undefined>(id: Id) => {
    const own: SoundState = current && current.id === id ? state : 'quiet';
    return { id, state: own, whyQuiet, onToggle };
  };
  return { sound: current && <SampleSound key={current.id} {...current} isWhole={isWhole} onState={setState} onFail={fail} />, playerOf };
}

/** What `playerOf` gives */
export interface SamplePlayer {
  /** Of the sample */
  id: string;
  state: SoundState;
  /** Why it cannot be played now */
  whyQuiet: string | null;
  onToggle: (id: string) => void;
}

interface PlayButtonProps extends SamplePlayer {
  /** Such as "the voice of Anna" */
  what: string;
}

export function PlayButton({ what, id, state, whyQuiet, onToggle }: PlayButtonProps) {
  const action = state === 'quiet' ? 'Play' : 'Stop';
  return (
    // A button that is disabled does not notice the pointer, so the reason is around it too
    <span title={whyQuiet ?? undefined} className="shrink-0">
      <Button
        variant="ghost" size="icon" disabled={whyQuiet !== null} aria-busy={state === 'loading'} onClick={() => onToggle(id)}
        title={whyQuiet ?? action} aria-label={`${action} ${what}`}
      >
        {state === 'loading' ? <Loader2 className="animate-spin" /> : state === 'playing' ? <Square fill="currentColor" /> : <Play fill="currentColor" />}
      </Button>
    </span>
  );
}
