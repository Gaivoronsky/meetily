import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';

export interface NotificationSettings {
  enabled: boolean;
  /** macOS does not let Tandem show them */
  denied: boolean;
}

/** The notifications about recordings, see src-tauri/src/notifications. macOS asks for them when they are switched on. */
export function useNotificationSettings() {
  const [settings, setSettings] = useState<NotificationSettings | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setSettings(await invoke<NotificationSettings>('get_notification_settings'));
      setError(null);
    } catch (error) {
      console.error('Failed to load the settings of the notifications:', error);
      setError(String(error));
    }
  }, []);
  // The user may come back from the system settings
  useEffect(() => {
    void load();
    window.addEventListener('focus', load);
    return () => window.removeEventListener('focus', load);
  }, [load]);

  const change = async (enabled: boolean) => {
    // At once: this also waits for what the user answers to macOS
    setSettings((settings) => settings && { ...settings, enabled });
    try {
      await invoke('set_notification_settings', { enabled });
    } catch (error) {
      toast.error('Could not change the setting', { description: String(error) });
    }
    await load();
  };

  return { settings, error, load, change };
}
