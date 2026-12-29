import React, { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs';
import type { DictationSettings } from '@/lib/dictation';

const OTHER_SOUND_ABOUT: Record<DictationSettings['other_sound'], string> = {
  pause: 'Music and videos stop while you speak, except during a recording. If something plays on, such as a game, the Mac is mute. Calls go on.',
  muffle: 'As from behind a door, except during a recording. Needs the permission for system audio, as recordings do. Without it the Mac is only quieter.',
  mute: 'The Mac is silent while you speak, except during a recording. A display without a volume stays loud.',
  lower: 'The Mac is quieter while you speak, except during a recording. A display without a volume stays loud.',
  keep: 'Nothing changes while you speak.',
};

interface DictationSoundProps {
  settings: DictationSettings;
  onChange: (choice: Partial<DictationSettings>) => void;
}

/** What is heard while the user dictates */
export function DictationSound({ settings, onChange }: DictationSoundProps) {
  /** While the slider moves */
  const [volume, setVolume] = useState<number | null>(null);
  const chooseSound = (choice: Partial<DictationSettings>) => {
    onChange(choice);
    invoke('play_dictation_sound', { settings: { ...settings, ...choice } }).catch((reason) => console.error('Failed to play the sound:', reason));
  };
  const saveVolume = () => {
    if (volume === null) return;
    chooseSound({ volume });
    setVolume(null);
  };

  return (
    <SettingsGroup title="Dictation">
      <SettingsRow label="Sound effects" description="At the start, at the end, and if nothing was heard">
        <Tabs value={settings.effects} onValueChange={(effects) => chooseSound({ effects: effects as DictationSettings['effects'] })}>
          <TabsList aria-label="Sound effects">
            <TabsTrigger value="soft">Soft</TabsTrigger>
            <TabsTrigger value="classic">Bell</TabsTrigger>
            <TabsTrigger value="mechanical">Click</TabsTrigger>
            <TabsTrigger value="off">Off</TabsTrigger>
          </TabsList>
        </Tabs>
      </SettingsRow>
      <SettingsRow label="Volume of the effects" htmlFor="effects-volume">
        <input
          id="effects-volume" type="range" min={0} max={100} value={Math.round((volume ?? settings.volume) * 100)} disabled={settings.effects === 'off'}
          onChange={(event) => setVolume(Number(event.target.value) / 100)} onPointerUp={saveVolume} onKeyUp={saveVolume} onBlur={saveVolume}
          className="w-48 accent-brand-bright disabled:opacity-40"
        />
      </SettingsRow>
      <SettingsRow label="Other sound" description={OTHER_SOUND_ABOUT[settings.other_sound]}>
        <Tabs value={settings.other_sound} onValueChange={(sound) => onChange({ other_sound: sound as DictationSettings['other_sound'] })}>
          <TabsList aria-label="Other sound">
            <TabsTrigger value="pause">Pause</TabsTrigger>
            <TabsTrigger value="muffle">Muffle</TabsTrigger>
            <TabsTrigger value="lower">Lower</TabsTrigger>
            <TabsTrigger value="mute">Mute</TabsTrigger>
            <TabsTrigger value="keep">Keep</TabsTrigger>
          </TabsList>
        </Tabs>
      </SettingsRow>
    </SettingsGroup>
  );
}
