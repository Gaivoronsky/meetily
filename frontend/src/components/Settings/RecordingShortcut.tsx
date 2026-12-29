import React from 'react';
import { ShortcutRow } from '@/components/Settings/ShortcutRow';
import { SettingsError, SettingsGroup } from '@/components/ui/settings-group';
import { useRecordingWindow } from '@/contexts/RecordingWindowContext';
import { pauseAllShortcuts, useShortcutOwner } from '@/hooks/useShortcutOwner';
import { DEFAULT_SHORTCUT } from '@/lib/shortcut';

/** The keys that record a meeting. They are stored with the settings of the recording window. */
export function RecordingShortcut() {
  const ownerOf = useShortcutOwner('recording');
  const { settings, error, reload, change } = useRecordingWindow();

  if (!settings) {
    return error && (
      <SettingsGroup title="Recording of meetings">
        <SettingsError message="Could not load the shortcut for recordings" error={error} onRetry={reload} />
      </SettingsGroup>
    );
  }
  if (!settings.supported) return null;
  return (
    <SettingsGroup title="Recording of meetings">
      <ShortcutRow
        id="recording-shortcut"
        label="Start and stop from any app"
        description={ownerOf(settings.shortcut ?? '')
          ? <span className="text-warn-ink">{`Already used by ${ownerOf(settings.shortcut ?? '')}. Choose other keys.`}</span>
          : 'Also works while Meetily is hidden.'}
        value={settings.shortcut}
        defaultValue={DEFAULT_SHORTCUT}
        onChange={(shortcut) => change({ shortcut })}
        ownerOf={ownerOf} onListening={pauseAllShortcuts}
      />
    </SettingsGroup>
  );
}
