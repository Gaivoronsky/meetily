import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { VoiceModels } from '@/components/Dictation/VoiceModel';
import { Select, SelectContent, SelectGroup, SelectItem, SelectLabel, SelectTrigger, SelectValue } from '@/components/ui/select';
import { SettingsRow } from '@/components/ui/settings-group';
import { useConfig } from '@/contexts/ConfigContext';
import { voiceCompany } from '@/lib/dictation';

const HERE = 'here';

/** Who writes a finished meeting. A company gets the sound of everybody in it, every time and without another question. */
export function MeetingWriterRow({ savesSound }: { savesSound: boolean }) {
  const { companyAfterRecording: choice, setCompanyAfterRecording } = useConfig();
  /** null until it is known */
  const [known, setKnown] = useState<VoiceModels | null>(null);
  useEffect(() => {
    invoke<VoiceModels>('get_voice_models').then(setKnown).catch((error) => console.error('Failed to load the voice models of companies:', error));
  }, []);
  const hasKey = (id: string) => known?.with_key.includes(id.split('/')[0]) ?? false;
  // A choice whose key is gone is still shown: it would count again with the next key
  const offered = (known?.models ?? []).filter(({ id }) => id === choice || hasKey(id));
  const company = choice ? voiceCompany({ voice_model: choice }) : null;

  const about = () => {
    if (!savesSound) return 'Requires "Save audio recordings".';
    if (!choice) {
      return offered.length > 0
        ? 'The sound stays on this computer. A company would get the sound of everybody in every meeting, and your key there would pay for it.'
        : 'The sound stays on this computer. Voice models of companies are offered here if there is a key of yours for them.';
    }
    return (
      <>
        <span className="text-warn-ink">
          {`The sound of everybody in every meeting is sent to ${company} when the recording stops, and your key there pays for it. `}
        </span>
        You may have to ask the others first. It begins with the next recording. Imported and continued meetings are not sent.
        {known && !hasKey(choice) && <span className="text-warn-ink">{` There is no key for ${company} now, so nothing is sent.`}</span>}
      </>
    );
  };

  return (
    <SettingsRow htmlFor="meeting-writer" label="After the recording, write it with" description={about()}>
      <Select value={(savesSound && choice) || HERE} onValueChange={(value) => setCompanyAfterRecording(value === HERE ? null : value)} disabled={!savesSound}>
        <SelectTrigger id="meeting-writer" aria-describedby="meeting-writer-about" className="w-56">
          <SelectValue placeholder={company} />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value={HERE}>The model on this computer</SelectItem>
          {offered.length > 0 && (
            <SelectGroup>
              <SelectLabel>Sends the sound, with your own key</SelectLabel>
              {offered.map(({ id, company: name, name: model }) => <SelectItem key={id} value={id}>{`${name} ${model}`}</SelectItem>)}
            </SelectGroup>
          )}
        </SelectContent>
      </Select>
    </SettingsRow>
  );
}
