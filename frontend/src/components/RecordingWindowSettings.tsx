import React from 'react';
import { EyeOff } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import { ShortcutRow } from '@/components/Settings/ShortcutRow';
import { SettingsError, SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';
import { useRecordingWindow, type RecordingWindowSettings as Settings } from '@/contexts/RecordingWindowContext';
import { DEFAULT_SHORTCUT, shortcutName } from '@/lib/shortcut';
import { cn } from '@/lib/utils';

/** Superwhisper records with it, unless the user has changed it there */
const SUPERWHISPER_SHORTCUT = 'alt+Space';

function pauseShortcut(paused: boolean) {
  invoke('pause_recording_shortcut', { paused }).catch((error) => console.error('Failed to pause the shortcut:', error));
}

function Wave({ heights }: { heights: number[] }) {
  return (
    <span className="flex items-center gap-px">
      {heights.map((height, index) => <span key={index} className="w-px rounded-full bg-ink" style={{ height }} />)}
    </span>
  );
}

const STYLES: Array<{ id: Settings['style']; name: string; picture: React.ReactNode }> = [
  {
    id: 'classic',
    name: 'Classic',
    picture: (
      <span className="flex h-[30px] w-[60px] flex-col items-center rounded-sm bg-black p-0.5">
        <span className="flex flex-1 items-center">
          <Wave heights={[3, 5, 4, 7, 9, 5, 3, 4, 8, 6, 3, 5, 7, 11, 13, 9, 11, 6, 4, 7, 5, 8, 4, 6, 3]} />
        </span>
        <span className="h-[7px] w-full rounded-[3px] bg-raised" />
      </span>
    ),
  },
  {
    id: 'mini',
    name: 'Mini',
    picture: (
      <span className="flex h-5 w-[50px] items-center justify-center rounded-full bg-black">
        <Wave heights={[3, 7, 10, 5, 8, 11, 6, 9, 4, 6, 3]} />
      </span>
    ),
  },
  { id: 'none', name: 'None', picture: <EyeOff aria-hidden="true" className="size-4 text-ink-muted" /> },
];

function StylePicker({ value, onChange }: { value: Settings['style']; onChange: (style: Settings['style']) => void }) {
  return (
    <div role="radiogroup" aria-label="Style" className="flex gap-4">
      {STYLES.map(({ id, name, picture }) => (
        <label key={id} className={cn('relative text-center text-ctl', value === id ? 'font-medium text-ink' : 'text-ink-muted hover:text-ink')}>
          {/* The arrow keys move between radio buttons of the same name */}
          <input
            type="radio" name="recording-window-style" value={id} checked={value === id} onChange={() => onChange(id)}
            className="peer sr-only"
          />
          <span
            className={cn(
              'mb-1.5 flex h-[46px] w-[95px] items-center justify-center rounded-md border border-line bg-control [outline-style:solid] outline-offset-1 peer-focus-visible:ring-[5px] peer-focus-visible:ring-ring/50',
              value === id ? 'bg-brand-soft outline-2 outline-brand-bright' : 'outline-0',
            )}
          >
            {picture}
          </span>
          {name}
        </label>
      ))}
    </div>
  );
}

/** The window over all programs that shows and controls a recording. */
export function RecordingWindowSettings() {
  const { settings, error, reload, change } = useRecordingWindow();

  if (!settings) {
    return error && (
      <SettingsGroup title="Recording window">
        <SettingsError message="Could not load the settings of the recording window" error={error} onRetry={reload} />
      </SettingsGroup>
    );
  }
  if (!settings.supported) return null;

  const isShown = settings.style !== 'none';
  return (
    <SettingsGroup
      title="Recording window"
      footer={isShown && 'Esc discards the recording, but only while the pointer is over the window.'}
    >
      <SettingsRow label="Style" description="Appears over all programs with every recording." className="items-start">
        <StylePicker value={settings.style} onChange={(style) => change({ style })} />
      </SettingsRow>
      <SettingsRow
        htmlFor="keep-on-screen"
        label="Keep on screen"
        description={isShown
          ? 'A small pill stays when nothing is recorded. Point at it to start a recording.'
          : 'Requires the classic or the mini window.'}
      >
        <Switch
          id="keep-on-screen"
          aria-describedby="keep-on-screen-about"
          checked={isShown && settings.keep_on_screen}
          onCheckedChange={(keep_on_screen) => change({ keep_on_screen })}
          disabled={!isShown}
        />
      </SettingsRow>
      <SettingsRow
        htmlFor="live-text"
        label="Live text"
        description="Shows the last phrases instead of the wave. A click on either switches."
      >
        <Switch id="live-text" checked={settings.live_text} onCheckedChange={(live_text) => change({ live_text })} />
      </SettingsRow>
      <ShortcutRow
        id="recording-shortcut"
        label="Start and stop from any app"
        description={settings.shortcut === SUPERWHISPER_SHORTCUT
          ? (
            <span className="text-warn-ink">
              {`Superwhisper uses ${shortcutName(SUPERWHISPER_SHORTCUT)} too. Choose other keys here or there.`}
            </span>
          )
          : 'Also works while Meetily is hidden.'}
        value={settings.shortcut}
        defaultValue={DEFAULT_SHORTCUT}
        onChange={(shortcut) => change({ shortcut })}
        onListening={pauseShortcut}
      />
    </SettingsGroup>
  );
}
