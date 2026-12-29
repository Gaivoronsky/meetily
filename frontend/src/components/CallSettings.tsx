import React from 'react';
import { X } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { SettingsBlock, SettingsError, SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { useCallSettings } from '@/hooks/useCallSettings';

const DESCRIPTIONS = {
  off: 'Meetily can notice when another app uses the microphone for a call.',
  ask: 'Shows a card with a Record button when another app uses the microphone for a call. Meetily sees which app it is, but does not listen until you record. When the call has ended, a recording from the card stops after a countdown of 9 seconds.',
  automatic: 'Records every call at once, and stops 9 seconds after a card that says so. Tell the others that you record.',
};

/** Offers to record calls, see src-tauri/src/call_detection. */
export function CallSettings() {
  const { settings, error, load, change } = useCallSettings();

  if (!settings) {
    return error && (
      <SettingsGroup title="Calls">
        <SettingsError message="Could not load the call settings" error={error} onRetry={load} />
      </SettingsGroup>
    );
  }

  const calls = !settings.supported || !settings.enabled ? 'off' : settings.automatic ? 'automatic' : 'ask';
  return (
    <SettingsGroup title="Calls">
      <SettingsRow
        htmlFor="offer-calls"
        label="When a call starts"
        description={settings.supported ? DESCRIPTIONS[calls] : 'Requires macOS 14.2 or later.'}
      >
        <Select
          value={calls}
          onValueChange={(value) => change('set_call_offers', { enabled: value !== 'off', automatic: value === 'automatic' })}
          disabled={!settings.supported}
        >
          <SelectTrigger id="offer-calls" className="w-44"><SelectValue /></SelectTrigger>
          <SelectContent>
            <SelectItem value="off">Do nothing</SelectItem>
            <SelectItem value="ask">Offer to record</SelectItem>
            <SelectItem value="automatic">Record</SelectItem>
          </SelectContent>
        </Select>
      </SettingsRow>
      {settings.enabled && settings.muted.length > 0 && (
        <SettingsBlock className="flex flex-wrap items-center gap-1.5 text-sm">
          <span className="mr-1">{settings.automatic ? 'Never recorded:' : 'Never offered:'}</span>
          {settings.muted.map(({ id, name }) => (
            <Button
              key={id}
              size="sm"
              variant="outline"
              title={settings.automatic ? `Record calls in ${name} again` : `Offer calls in ${name} again`}
              onClick={() => change('unmute_call_app', { id })}
            >
              {name} <X className="text-ink-muted" />
            </Button>
          ))}
        </SettingsBlock>
      )}
    </SettingsGroup>
  );
}
