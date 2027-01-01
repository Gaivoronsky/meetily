import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';
import { errorText } from '@/lib/utils';

/** Numbers for the others in the live transcript, see src-tauri/src/diarization/live.rs. The models come only with the button. */
export function LiveSpeakersRow({ isOn, onChange }: { isOn: boolean; onChange: (isOn: boolean) => void }) {
  /** null until it is known */
  const [hasModels, setHasModels] = useState<boolean | null>(null);
  /** null if nothing is downloaded */
  const [percent, setPercent] = useState<number | null>(null);
  useEffect(() => {
    invoke<boolean>('has_speaker_models').then(setHasModels).catch((error) => console.error('Failed to look for the speaker models:', error));
    const listening = listen<number>('speaker-models-progress', ({ payload }) => setPercent((current) => (current === null ? null : payload)));
    return () => { void listening.then((stop) => stop()); };
  }, []);

  const download = async () => {
    setPercent(0);
    try {
      await invoke('download_speaker_models');
      setHasModels(true);
    } catch (error) {
      toast.error('Could not download the models', { description: errorText(error), duration: 10_000 });
    }
    setPercent(null);
  };
  const isMissing = isOn && hasModels === false;

  return (
    <SettingsRow
      htmlFor="tell-others-apart"
      label="Tell the others apart while recording"
      description={(
        <>
          The live text of a call says “Speaker 1” and “Speaker 2” instead of “Others”, from the next recording on. This is
          rough, and uses some battery. The saved meeting does not have these names.{' '}
          {isMissing
            ? <span className="text-warn-ink">The models for it are not on this device yet, so nothing changes until you download them.</span>
            : hasModels === false && 'Needs 36 MB of models, which are not downloaded by themselves.'}
        </>
      )}
    >
      {isMissing && (
        <Button variant="outline" disabled={percent !== null} onClick={() => void download()}>
          <span className="tabular-nums">{percent === null ? 'Download 36 MB' : `Downloading... ${percent}%`}</span>
        </Button>
      )}
      <Switch id="tell-others-apart" aria-describedby="tell-others-apart-about" checked={isOn} onCheckedChange={onChange} />
    </SettingsRow>
  );
}
