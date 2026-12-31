import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { CalendarSettings } from '@/components/CalendarSettings';
import { CallSettings } from '@/components/CallSettings';
import { changeRecordingsFolder, FolderRow } from '@/components/Settings/FolderRow';
import { LiveSpeakersRow } from '@/components/Settings/LiveSpeakersRow';
import { MeetingWriterRow } from '@/components/Settings/MeetingWriterRow';
import { DeleteVoicesRow, PeopleByVoiceRow } from '@/components/Settings/PeopleByVoiceRow';
import { SettingsError, SettingsGroup, SettingsLoading, SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';
import { toast } from 'sonner';
import { useConfig } from '@/contexts/ConfigContext';
import { useRecordingPreferences } from '@/hooks/useRecordingPreferences';

export function RecordingSettings() {
  const { preferences, error, loadPreferences, savePreferences } = useRecordingPreferences();
  const [showRecordingNotification, setShowRecordingNotification] = useState(true);
  const {
    identifySpeakersAfterRecording,
    setIdentifySpeakersAfterRecording,
    companyAfterRecording,
  } = useConfig();

  // Load recording notification preference
  useEffect(() => {
    const loadNotificationPref = async () => {
      try {
        const { Store } = await import('@tauri-apps/plugin-store');
        const store = await Store.load('preferences.json');
        const show = await store.get<boolean>('show_recording_notification') ?? true;
        setShowRecordingNotification(show);
      } catch (error) {
        console.error('Failed to load notification preference:', error);
      }
    };
    loadNotificationPref();
  }, []);

  const handleAutoSaveToggle = async (enabled: boolean) => {
    if (!preferences) return;
    await savePreferences({ ...preferences, auto_save: enabled });
  };

  const handleOpenFolder = async () => {
    try {
      await invoke('open_recordings_folder');
    } catch (error) {
      console.error('Failed to open recordings folder:', error);
      toast.error('Could not open the folder', { description: String(error) });
    }
  };

  const handleNotificationToggle = async (enabled: boolean) => {
    try {
      setShowRecordingNotification(enabled);
      const { Store } = await import('@tauri-apps/plugin-store');
      const store = await Store.load('preferences.json');
      await store.set('show_recording_notification', enabled);
      await store.save();
    } catch (error) {
      console.error('Failed to save notification preference:', error);
      setShowRecordingNotification(!enabled);
      toast.error('Could not change the reminder', { description: String(error) });
    }
  };

  if (!preferences && !error) return <SettingsLoading>Loading the recording settings...</SettingsLoading>;

  return (
    <div className="space-y-5">
      <SettingsGroup title="Recordings">
        {error && (
          <SettingsError message="Could not load the recording settings" error={error} onRetry={loadPreferences} />
        )}
        {preferences && (
          <SettingsRow
            htmlFor="save-audio"
            label="Save audio recordings"
            description={preferences.auto_save
              ? 'One file for each meeting, saved when the recording stops.'
              : <span className="text-warn-ink">Only the transcript is kept. The audio is lost when a recording stops.</span>}
          >
            <Switch id="save-audio" aria-describedby="save-audio-about" checked={preferences.auto_save} onCheckedChange={handleAutoSaveToggle} />
          </SettingsRow>
        )}
        {preferences?.auto_save && (
          <>
            <FolderRow
              label="Recordings folder" note="For new meetings. The others stay where they are."
              path={preferences.save_folder || 'Default folder'} onOpen={handleOpenFolder} onChange={changeRecordingsFolder}
            />
            <SettingsRow label="File format">
              <span className="text-sm text-ink-muted">{preferences.file_format.toUpperCase()}</span>
            </SettingsRow>
          </>
        )}
        {preferences && (
          <SettingsRow
            htmlFor="identify-speakers"
            label="Identify speakers after recording"
            description={!preferences.auto_save
              ? 'Requires "Save audio recordings".'
              : companyAfterRecording
                ? 'Labels who said what. That is found on this device, and the company below writes the words. The first use downloads 36 MB.'
                : 'Transcribes the recording again in the background and labels who said what. Runs on this device; the first use downloads 36 MB.'}
          >
            <Switch
              id="identify-speakers"
              aria-describedby="identify-speakers-about"
              checked={preferences.auto_save && identifySpeakersAfterRecording}
              onCheckedChange={setIdentifySpeakersAfterRecording}
              disabled={!preferences.auto_save}
            />
          </SettingsRow>
        )}
        {preferences && (
          <PeopleByVoiceRow
            isOn={preferences.recognize_people ?? true}
            onChange={(recognize_people) => savePreferences({ ...preferences, recognize_people })}
          />
        )}
        <DeleteVoicesRow />
        {preferences && <MeetingWriterRow savesSound={preferences.auto_save} />}
        {preferences && (
          <LiveSpeakersRow
            isOn={preferences.tell_others_apart ?? false}
            onChange={(tell_others_apart) => savePreferences({ ...preferences, tell_others_apart })}
          />
        )}
        <SettingsRow
          htmlFor="remind-participants"
          label="Remind me to inform participants"
          description="Shows a notice when a recording starts."
        >
          <Switch
            id="remind-participants"
            checked={showRecordingNotification}
            onCheckedChange={handleNotificationToggle}
          />
        </SettingsRow>
      </SettingsGroup>

      <CallSettings />
      <CalendarSettings />
    </div>
  );
}
