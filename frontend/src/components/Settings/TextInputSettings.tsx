import React from 'react';
import { PermissionCard } from '@/components/Dictation/PermissionCard';
import { DictationNotLoaded } from '@/components/Settings/DictationNotLoaded';
import { SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';
import { useDictation } from '@/contexts/DictationContext';
import { WITHOUT_RETURN } from '@/lib/dictation';

/** How the text of a dictation comes into the program in front */
export function TextInputSettings() {
  const { overview, changeSettings } = useDictation();
  if (!overview) return <DictationNotLoaded />;
  const { settings } = overview;
  // A mode can insert the text although the setting is off, also only at one of its places
  const canInsert = settings.auto_paste || overview.modes.modes.some((mode) => mode.auto_paste || Object.values(mode.tunings).some((tuning) => tuning.auto_paste));

  return (
    <div className="space-y-6">
      <PermissionCard />
      <SettingsGroup footer={WITHOUT_RETURN}>
        <SettingsRow htmlFor="auto-paste" label="Insert where the cursor is" description="Otherwise the text is only copied.">
          <Switch id="auto-paste" checked={settings.auto_paste} onCheckedChange={(auto_paste) => changeSettings({ auto_paste })} />
        </SettingsRow>
        <SettingsRow htmlFor="types-text" label="Type instead of pasting" description="For programs that take no paste. Slower, and the clipboard is not used.">
          <Switch id="types-text" checked={settings.types_text} disabled={!settings.auto_paste} onCheckedChange={(types_text) => changeSettings({ types_text })} />
        </SettingsRow>
        <SettingsRow htmlFor="keep-clipboard" label="Keep what I have copied" description="The clipboard gets its content back after the text was inserted.">
          <Switch id="keep-clipboard" checked={settings.keep_clipboard} disabled={!settings.auto_paste || settings.types_text} onCheckedChange={(keep_clipboard) => changeSettings({ keep_clipboard })} />
        </SettingsRow>
        <SettingsRow htmlFor="clipboard-history" label="Show dictations to clipboard managers">
          <Switch id="clipboard-history" checked={settings.clipboard_history} onCheckedChange={(clipboard_history) => changeSettings({ clipboard_history })} />
        </SettingsRow>
        <SettingsRow
          htmlFor="shift-sends" label="Hold Shift to send"
          description={canInsert ? 'Also presses Return if Shift is down when the text is inserted.' : 'Needs “Insert where the cursor is”, here or in a mode.'}
        >
          <Switch id="shift-sends" checked={settings.shift_sends} disabled={!canInsert} onCheckedChange={(shift_sends) => changeSettings({ shift_sends })} />
        </SettingsRow>
      </SettingsGroup>
    </div>
  );
}
