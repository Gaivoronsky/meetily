import React, { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { SettingsError, SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';
import type { useUpdates } from '@/hooks/useUpdates';
import { dayLabel, timeOfDay } from '@/lib/time';
import { IN_PLACE, useUpdateDialog } from './UpdateDialog';

function lastLook(seconds: number | null): string {
  if (seconds === null) return 'Tandem has not looked for a new version yet.';
  const date = new Date(seconds * 1000);
  return `Last look: ${dayLabel(date)}, ${timeOfDay(date)}.`;
}

/** In Settings > Application. Nothing in an app without updates */
export function UpdateSettings({ updates, error, load, change }: ReturnType<typeof useUpdates>) {
  const [isLooking, setIsLooking] = useState(false);
  /** Only of the look that the user has asked for */
  const [answer, setAnswer] = useState<{ problem: string | null } | null>(null);
  const { open, dialog } = useUpdateDialog(updates);

  if (error) return <SettingsGroup title="Updates"><SettingsError message="Could not load what is known about updates" error={error} onRetry={load} /></SettingsGroup>;
  if (!updates) return null;
  const { version, looks, last_look, found, is_in_place } = updates;

  const look = async () => {
    setIsLooking(true);
    setAnswer(null);
    try {
      await invoke('look_for_update');
      // Otherwise it would say for a moment that there is nothing
      await load();
      setAnswer({ problem: null });
    } catch (error) {
      setAnswer({ problem: String(error) });
    }
    setIsLooking(false);
  };

  return (
    <SettingsGroup title="Updates">
      <SettingsRow
        htmlFor="daily-look" label="Look for a new version once a day"
        description="Tandem asks GitHub for a small file. GitHub sees your IP address, and nothing about you or your meetings."
      >
        <Switch id="daily-look" checked={looks === true} onCheckedChange={(enabled) => void change('set_daily_look', { enabled })} />
      </SettingsRow>
      <SettingsRow
        label={`Version ${version}`}
        description={(
          <span role="status">
            {lastLook(last_look)}{' '}
            {answer?.problem && <span className="text-warn-ink">{answer.problem}</span>}
            {answer && !answer.problem && (found ? `Tandem ${found.version} is out.` : 'There is no newer version.')}
          </span>
        )}
      >
        <Button variant="outline" onClick={() => void look()} disabled={isLooking}>
          {isLooking && <Loader2 className="animate-spin" />}{isLooking ? 'Checking...' : 'Check now'}
        </Button>
      </SettingsRow>
      {found && (
        <SettingsRow label={`Tandem ${found.version} is out`} description={is_in_place ? IN_PLACE : undefined}>
          <Button variant="outline" onClick={open}>Update...</Button>
        </SettingsRow>
      )}
      {dialog}
    </SettingsGroup>
  );
}
