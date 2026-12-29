import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';

export interface CallSettingsState {
  supported: boolean;
  enabled: boolean;
  /** Records without asking */
  automatic: boolean;
  muted: Array<{ id: string; name: string }>;
  open_at_login: boolean;
}

/** The offers to record calls, and opening at login, which Rust keeps with them. See src-tauri/src/call_detection. */
export function useCallSettings() {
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

  return { settings, error, load, change };
}
