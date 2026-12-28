import React, { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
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

  const load = useCallback(async () => {
    try {
      setSettings(await invoke<CallSettingsState>('get_call_settings'));
    } catch (error) {
      console.error('Failed to load call settings:', error);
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

  if (!settings) return null;

  return (
    <>
      <div className="p-4 border rounded-lg space-y-4">
        <div className="flex items-center justify-between gap-4">
          <div className="flex-1">
            <div className="font-medium">Offer to Record Calls</div>
            <div className="text-sm text-gray-600">
              {settings.supported
                ? 'When another app uses the microphone for a call, show a card with a Record button. Meetily sees which app uses the microphone, but does not listen until you record.'
                : 'Requires macOS 14.2 or later.'}
            </div>
          </div>
          <Switch
            aria-label="Offer to Record Calls"
            checked={settings.supported && settings.enabled}
            onCheckedChange={(enabled) => change('set_call_offers', { enabled })}
            disabled={!settings.supported}
          />
        </div>
        {settings.enabled && settings.muted.length > 0 && (
          <div className="flex flex-wrap items-center gap-2 text-sm text-gray-600">
            Never offered:
            {settings.muted.map(({ id, name }) => (
              <Button
                key={id}
                size="sm"
                variant="outline"
                title={`Offer calls in ${name} again`}
                onClick={() => change('unmute_call_app', { id })}
              >
                {name} ×
              </Button>
            ))}
          </div>
        )}
      </div>

      <div className="flex items-center justify-between gap-4 p-4 border rounded-lg">
        <div className="flex-1">
          <div className="font-medium">Open Meetily at Login</div>
          <div className="text-sm text-gray-600">
            Meetily starts in the background, with an icon in the menu bar.
          </div>
        </div>
        <Switch
          aria-label="Open Meetily at Login"
          checked={settings.open_at_login}
          onCheckedChange={(enabled) => change('set_open_at_login', { enabled })}
        />
      </div>
    </>
  );
}
