"use client"

import { useContext, useEffect, useState, useRef } from "react"
import { invoke } from "@tauri-apps/api/core"
import { toast } from "sonner"
import { changeRecordingsFolder, FolderRow } from "@/components/Settings/FolderRow"
import { CommandLineTool } from "@/components/Settings/CommandLineTool"
import { ThemePicker } from "@/components/Settings/ThemePicker"
import { SettingsGroup, SettingsLoading, SettingsRow } from "@/components/ui/settings-group"
import { Switch } from "@/components/ui/switch"
import Analytics from "@/lib/analytics"
import AnalyticsConsentSwitch from "./AnalyticsConsentSwitch"
import { useConfig } from "@/contexts/ConfigContext"
import { DictationContext } from "@/contexts/DictationContext"

export function PreferenceSettings() {
  const {
    notificationSettings,
    storageLocations,
    isLoadingPreferences,
    loadPreferences,
    updateNotificationSettings
  } = useConfig();

  // Its settings also say how the app shows itself on macOS
  const dictation = useContext(DictationContext);
  const [isLoadRequested, setIsLoadRequested] = useState(false);
  const isLoading = !isLoadRequested || isLoadingPreferences;
  const hasTrackedViewRef = useRef(false);
  const notifications = notificationSettings?.notification_preferences;

  // Lazy load preferences on mount (only loads if not already cached)
  useEffect(() => {
    loadPreferences().then(() => setIsLoadRequested(true));
  }, [loadPreferences]);

  // Track preferences viewed analytics on every visit (once per mount)
  useEffect(() => {
    if (isLoading || hasTrackedViewRef.current) return;
    hasTrackedViewRef.current = true;
    void Analytics.track('preferences_viewed', {
      notifications_enabled: notifications?.show_recording_started ? 'true' : 'false'
    });
  }, [isLoading, notifications]);

  const handleNotificationsToggle = async (enabled: boolean) => {
    if (!notificationSettings) return;
    try {
      await updateNotificationSettings({
        ...notificationSettings,
        notification_preferences: {
          ...notificationSettings.notification_preferences,
          show_recording_started: enabled,
          show_recording_stopped: enabled,
        }
      });
      await Analytics.track('notification_settings_changed', {
        notifications_enabled: enabled.toString()
      });
    } catch (error) {
      console.error('Failed to update notification settings:', error);
      toast.error('Could not change the notifications', { description: String(error) });
    }
  };

  const handleOpenFolder = async (folderType: 'database' | 'models' | 'recordings') => {
    try {
      switch (folderType) {
        case 'database':
          await invoke('open_database_folder');
          break;
        case 'models':
          await invoke('open_models_folder');
          break;
        case 'recordings':
          await invoke('open_recordings_folder');
          break;
      }

      // Track storage folder access
      await Analytics.track('storage_folder_opened', {
        folder_type: folderType
      });
    } catch (error) {
      console.error(`Failed to open ${folderType} folder:`, error);
      toast.error('Could not open the folder', { description: String(error) });
    }
  };

  if (isLoading) return <SettingsLoading>Loading the settings...</SettingsLoading>;

  const unknownPath = 'The path could not be loaded';

  return (
    <div className="space-y-5">
      <SettingsGroup>
        <SettingsRow label="Theme" description="Auto follows the system"><ThemePicker /></SettingsRow>
        <SettingsRow
          htmlFor="notifications"
          label="Notifications"
          description={notifications
            ? 'When a recording starts and stops'
            : <span className="text-warn-ink">This setting could not be loaded. Open the settings again to retry.</span>}
        >
          <Switch
            id="notifications"
            checked={!!notifications?.show_recording_started && notifications.show_recording_stopped}
            onCheckedChange={handleNotificationsToggle}
            disabled={!notifications}
          />
        </SettingsRow>
        {dictation?.overview?.supported && (
          <SettingsRow htmlFor="shows-in-dock" label="Show in the Dock" description="Otherwise Meetily lives only in the menu bar.">
            <Switch
              id="shows-in-dock" checked={dictation.overview.settings.shows_in_dock}
              onCheckedChange={(shows_in_dock) => dictation.changeSettings({ shows_in_dock })}
            />
          </SettingsRow>
        )}
      </SettingsGroup>

      <SettingsGroup title="Files">
        <FolderRow
          label="Recordings"
          path={storageLocations?.recordings ?? unknownPath}
          onOpen={() => handleOpenFolder('recordings')}
          onChange={changeRecordingsFolder}
        />
        <FolderRow
          label="Meetings and transcripts"
          path={storageLocations?.database ?? unknownPath}
          onOpen={() => handleOpenFolder('database')}
        />
        <FolderRow
          label="Models"
          path={storageLocations?.models ?? unknownPath}
          onOpen={() => handleOpenFolder('models')}
        />
      </SettingsGroup>

      {dictation?.overview?.supported && <CommandLineTool />}

      <AnalyticsConsentSwitch />
    </div>
  )
}
