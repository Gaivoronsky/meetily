import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

/**
 * The microphone that the stars in the settings of dictation choose if none is chosen for recordings.
 * Null: the one of the system.
 */
export function usePreferredMicrophone(): string | null {
  const [name, setName] = useState<string | null>(null);
  useEffect(() => {
    const load = () => invoke<string | null>('get_preferred_microphone')
      .then(setName)
      .catch((error) => console.error('Failed to find the preferred microphone:', error));
    void load();
    const listening = listen('dictation-changed', load);
    // It may have been connected or disconnected meanwhile
    window.addEventListener?.('focus', load);
    return () => {
      void listening.then((stop) => stop());
      window.removeEventListener?.('focus', load);
    };
  }, []);
  return name;
}
