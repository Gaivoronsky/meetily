import React, { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';

interface CalendarState {
  supported: boolean;
  /** macOS does not let Meetily see the calendars */
  denied: boolean;
  reminds: boolean;
  shows_next: boolean;
  /** Titles and names are kept with the meetings */
  names_recordings: boolean;
}

/** Meetings of the calendars, see src-tauri/src/calendar. macOS asks for them at the first switch. */
export function CalendarSettings() {
  const [state, setState] = useState<CalendarState | null>(null);
  const load = useCallback(async () => {
    try {
      setState(await invoke<CalendarState>('get_calendar_settings'));
    } catch (error) {
      console.error('Failed to load the calendar settings:', error);
    }
  }, []);
  // The user may come back from the system settings
  useEffect(() => {
    void load();
    window.addEventListener('focus', load);
    return () => window.removeEventListener('focus', load);
  }, [load]);
  if (!state?.supported) return null;

  const change = async (choice: Partial<CalendarState>) => {
    const { reminds, shows_next, names_recordings } = { ...state, ...choice };
    setState({ ...state, ...choice });
    try {
      await invoke('set_calendar_settings', { settings: { reminds, shows_next, names_recordings } });
    } catch (error) {
      toast.error('Could not change the setting', { description: String(error) });
    }
    await load();
  };
  const isOn = state.reminds || state.shows_next || state.names_recordings;
  return (
    <SettingsGroup
      title="Calendar" description="Meetings of the Calendar app, also from Google if it is added there."
      footer={state.denied && isOn
        ? <span className="text-warn-ink">Allow Meetily in System Settings, Privacy & Security, Calendars.</span>
        : state.names_recordings
          ? 'Meetily only reads them. If a service on the internet writes your summaries, the names of the invited people leave this Mac.'
          : 'Meetily only reads them. Nothing of them is stored or sent.'}
    >
      <SettingsRow htmlFor="calendar-reminds" label="Remind me of meetings" description="A minute before, with a button that joins the call and records it. When the call has ended, that recording stops after a countdown.">
        <Switch id="calendar-reminds" checked={state.reminds} onCheckedChange={(reminds) => change({ reminds })} />
      </SettingsRow>
      <SettingsRow htmlFor="calendar-next" label="Next meeting in the menu bar" description="From 15 minutes before until it ends.">
        <Switch id="calendar-next" checked={state.shows_next} onCheckedChange={(shows_next) => change({ shows_next })} />
      </SettingsRow>
      <SettingsRow
        htmlFor="calendar-names" label="Use titles and names for recordings"
        description="A recording during a meeting gets its title, and the invited people are offered as names of the speakers. Both are kept with the meeting, and the names go to the model that writes the summary."
      >
        <Switch id="calendar-names" checked={state.names_recordings} onCheckedChange={(names_recordings) => change({ names_recordings })} />
      </SettingsRow>
    </SettingsGroup>
  );
}
