import React, { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { X } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { SettingsBlock, SettingsError, SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';

interface CallSettingsState {
  supported: boolean;
  enabled: boolean;
  muted: Array<{ id: string; name: string }>;
  open_at_login: boolean;
}

/** Offers to record calls, see src-tauri/src/call_detection. */
export function CallSettings() {
  const [settings, setSettings] = useState<CallSettingsState | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setSettings(await invoke<CallSettingsState>('get_call_settings'));
      setError(null);
    } catch (error) {
      console.error('Failed to load call settings:', error);
      setError(String(error));
    }
  }, []);
  // An app can be muted on the card while this page is open.
  useEffect(() => {
    void load();
    window.addEventListener('focus', load);
    return () => window.removeEventListener('focus', load);
  }, [load]);

  const change = async (command: string, args: Record<string, unknown>) => {
    try {
      await invoke(command, args);
    } catch (error) {
      toast.error('Could not change the setting', { description: String(error) });
    }
    await load();
  };

  if (!settings) {
    return error && (
      <SettingsGroup title="Calls">
        <SettingsError message="Could not load the call settings" error={error} onRetry={load} />
      </SettingsGroup>
    );
  }

  return (
    <SettingsGroup title="Calls">
      <SettingsRow
        htmlFor="offer-calls"
        label="Offer to record calls"
        description={settings.supported
          ? 'Shows a card with a Record button when another app uses the microphone for a call. Meetily sees which app it is, but does not listen until you record.'
          : 'Requires macOS 14.2 or later.'}
      >
        <Switch
          id="offer-calls"
          checked={settings.supported && settings.enabled}
          onCheckedChange={(enabled) => change('set_call_offers', { enabled })}
          disabled={!settings.supported}
        />
      </SettingsRow>
      {settings.enabled && settings.muted.length > 0 && (
        <SettingsBlock className="flex flex-wrap items-center gap-1.5 text-sm">
          <span className="mr-1">Never offered:</span>
          {settings.muted.map(({ id, name }) => (
            <Button
              key={id}
              size="sm"
              variant="outline"
              title={`Offer calls in ${name} again`}
              onClick={() => change('unmute_call_app', { id })}
            >
              {name} <X className="text-ink-muted" />
            </Button>
          ))}
        </SettingsBlock>
      )}
      <SettingsRow
        htmlFor="open-at-login"
        label="Open Meetily at login"
        description="Starts in the background, with an icon in the menu bar."
      >
        <Switch
          id="open-at-login"
          checked={settings.open_at_login}
          onCheckedChange={(enabled) => change('set_open_at_login', { enabled })}
        />
      </SettingsRow>
    </SettingsGroup>
  );
}
