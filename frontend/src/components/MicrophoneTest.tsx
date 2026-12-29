import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { toast } from 'sonner';
import { AudioLevelMeter } from '@/components/AudioLevelMeter';
import { Button } from '@/components/ui/button';

/** From src-tauri/src/audio/level_monitor.rs, ten times a second. Without levels the test has ended by itself */
interface AudioLevelUpdate { levels: Array<{ rms_level: number; peak_level: number }> }

interface Test {
  /** Of the last moments, the newest at the end */
  peaks: number[];
  /** Something louder than the noise of a room has come */
  hasHeard: boolean;
  updates: number;
}

const START: Test = { peaks: Array<number>(24).fill(0), hasHeard: false, updates: 0 };
const SPEECH_PEAK = 0.02;
const UPDATES_WITHOUT_SPEECH = 50;

function describe(test: Test | null): string {
  if (!test) return 'Check that Meetily hears you.';
  if (test.updates === 0) return 'Opening the microphone...';
  if (test.hasHeard) return 'Meetily hears you.';
  return test.updates > UPDATES_WITHOUT_SPEECH
    ? 'Nothing is heard. Try another microphone, or check its volume and the permission for Meetily in the settings of the system.'
    : 'Say something.';
}

/** The commands can overtake each other, and an old stop would end a new test */
let last: Promise<unknown> = Promise.resolve();
const inTurn = (command: string, args?: Record<string, unknown>) => {
  const next = last.then(() => invoke(command, args));
  last = next.catch(() => {});
  return next;
};

interface MicrophoneTestProps {
  /** Null: the one that a recording takes by itself */
  device: string | null;
  disabled?: boolean;
  /** Only as the answer to a click: the microphone is on during the test */
  startsAtOnce?: boolean;
}

/** The real level of a microphone, only while the user tests it. */
export function MicrophoneTest({ device, disabled = false, startsAtOnce = false }: MicrophoneTestProps) {
  const [test, setTest] = useState<Test | null>(startsAtOnce ? START : null);
  const isTesting = test !== null;

  useEffect(() => {
    if (disabled) setTest(null);
  }, [disabled]);

  useEffect(() => {
    if (!isTesting) return;
    let isCurrent = true;
    setTest(START);
    const listening = listen<AudioLevelUpdate>('audio-levels', ({ payload: { levels: [level] } }) => {
      if (!isCurrent) return;
      setTest((before) => (before && level ? {
        peaks: [...before.peaks.slice(1), level.peak_level],
        hasHeard: before.hasHeard || level.peak_level >= SPEECH_PEAK,
        updates: before.updates + 1,
      } : null));
    });
    inTurn('start_audio_level_monitoring', { deviceName: device }).catch((error) => {
      console.error('Failed to test the microphone:', error);
      if (!isCurrent) return;
      setTest(null);
      toast.error('Could not test the microphone', { description: String(error) });
    });
    return () => {
      isCurrent = false;
      void listening.then((stop) => stop());
      inTurn('stop_audio_level_monitoring').catch((error) => console.error('Failed to end the test of the microphone:', error));
    };
  }, [isTesting, device]);

  return (
    <div className="flex min-h-7 items-center gap-4">
      <p role="status" className="min-w-0 flex-1 text-xs text-ink-muted">{describe(test)}</p>
      {test && <AudioLevelMeter label="Level of the microphone" peaks={test.peaks} />}
      <Button
        variant="outline" className="shrink-0" disabled={disabled}
        onClick={() => setTest(isTesting ? null : START)}
      >
        {isTesting ? 'Stop' : 'Test microphone'}
      </Button>
    </div>
  );
}
