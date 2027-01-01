import { useCallback, useEffect, useState } from 'react';
import { toast } from 'sonner';
import { useSettings } from '@/contexts/SettingsContext';
import { type TaskSettings, TasksAPI } from '@/lib/tasks';
import { errorText } from '@/lib/utils';

/** Whether tasks are looked for after a summary. Read again when the settings open and close, which are over the page */
export function useTaskSettings() {
  const isOpen = useSettings().section !== null;
  const [settings, setSettings] = useState<TaskSettings | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setSettings(await TasksAPI.settings());
      setError(null);
    } catch (reason) {
      console.error('Failed to load the settings for tasks:', reason);
      setError(errorText(reason));
    }
  }, []);
  useEffect(() => { void load(); }, [load, isOpen]);

  const change = async (next: TaskSettings) => {
    setSettings(next);
    try {
      await TasksAPI.setSettings(next);
    } catch (reason) {
      toast.error('Could not change the setting', { description: errorText(reason) });
      await load();
    }
  };
  return { settings, error, load, change };
}
