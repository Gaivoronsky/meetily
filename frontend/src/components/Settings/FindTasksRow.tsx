import React from 'react';
import { SettingsError, SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';
import { useTaskSettings } from '@/hooks/useTaskSettings';

/** Whether the model of a summary also looks for tasks, see src-tauri/src/tasks */
export function FindTasksRow() {
  const { settings, error, load, change } = useTaskSettings();
  if (!settings && error) return <SettingsError message="Could not load the setting for tasks" error={error} onRetry={() => void load()} />;
  return (
    <SettingsRow
      htmlFor="find-tasks" label="Find tasks"
      description="After a summary the same model reads the transcript once more and lists what was agreed. A model of a company counts that as a second request."
    >
      <Switch
        id="find-tasks" aria-describedby="find-tasks-about" disabled={!settings} checked={settings?.finds_tasks ?? false}
        onCheckedChange={(finds_tasks) => void change({ finds_tasks })}
      />
    </SettingsRow>
  );
}
