import React, { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Eye, EyeOff, Star } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { SettingsBlock, SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';
import type { DictationSettings } from '@/lib/dictation';
import { cn } from '@/lib/utils';

const toggled = (names: string[], name: string) => (names.includes(name) ? names.filter((other) => other !== name) : [...names, name]);

interface MicrophoneSettingsProps {
  settings: DictationSettings;
  onChange: (choice: Partial<DictationSettings>) => void;
}

/** Which microphones are taken if none is chosen for recordings */
export function MicrophoneSettings({ settings, onChange }: MicrophoneSettingsProps) {
  const [there, setThere] = useState<string[]>([]);
  useEffect(() => {
    invoke<string[]>('list_microphones').then(setThere).catch((error) => console.error('Failed to list the microphones:', error));
  }, []);
  const { starred_microphones: starred, hidden_microphones: hidden } = settings;
  // Those that are not connected now can still be changed, and a row does not go away under the pointer
  const seen = useRef<string[]>([]);
  const names = Array.from(new Set([...seen.current, ...starred, ...there, ...hidden]));
  seen.current = names;
  return (
    <SettingsGroup
      title="Microphones" description="For dictations and meetings, if none is chosen in Settings > Recording: the first one with a star is used, otherwise the one of the system. One that is crossed out is not offered, and used only if there is no other. While a Bluetooth headset starts, the microphone of the Mac listens, unless it is crossed out."
    >
      {names.length > 0 && (
        <SettingsBlock className="py-1.5">
          <ul>
            {names.map((name) => {
              const isStarred = starred.includes(name);
              const isHidden = hidden.includes(name);
              return (
                <li key={name} className="flex h-9 items-center gap-1">
                  <span className={cn('min-w-0 flex-1 truncate', isHidden && 'text-ink-muted line-through')} title={name}>{name}</span>
                  {!there.includes(name) && <span className="mr-1 text-xs text-ink-muted">Not connected</span>}
                  <Button
                    variant="ghost" size="icon" aria-pressed={isStarred} disabled={isHidden} title={`Prefer ${name}`}
                    onClick={() => onChange({ starred_microphones: toggled(starred, name) })}
                  >
                    <Star className={isStarred ? 'fill-warn text-warn' : undefined} />
                  </Button>
                  <Button
                    variant="ghost" size="icon" aria-pressed={isHidden} title={`Do not choose ${name} by itself`}
                    onClick={() => onChange({ hidden_microphones: toggled(hidden, name), starred_microphones: starred.filter((other) => other !== name) })}
                  >
                    {isHidden ? <EyeOff /> : <Eye />}
                  </Button>
                </li>
              );
            })}
          </ul>
        </SettingsBlock>
      )}
      <SettingsRow htmlFor="raise-microphone" label="Turn the microphone up" description="To its highest volume while you speak. Only the microphone of the system.">
        <Switch id="raise-microphone" checked={settings.raises_microphone} onCheckedChange={(raises_microphone) => onChange({ raises_microphone })} />
      </SettingsRow>
    </SettingsGroup>
  );
}
