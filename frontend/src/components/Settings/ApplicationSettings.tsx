"use client"

import { useContext, useEffect, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { toast } from "sonner"
import { DataFolderRow } from "@/components/Settings/DataFolderRow"
import { changeRecordingsFolder, FolderRow } from "@/components/Settings/FolderRow"
import { KeepDictationsRow } from "@/components/Settings/KeepDictationsRow"
import { PrivacyPolicyLink } from "@/components/PrivacyPolicyLink"
import { UpdateSettings } from "@/components/Updates/UpdateSettings"
import { SettingsError, SettingsGroup, SettingsLoading, SettingsRow } from "@/components/ui/settings-group"
import { Switch } from "@/components/ui/switch"
import { useConfig } from "@/contexts/ConfigContext"
import { DictationContext } from "@/contexts/DictationContext"
import { useCallSettings } from "@/hooks/useCallSettings"
import { useNotificationSettings } from "@/hooks/useNotificationSettings"
import { usePlatform } from "@/hooks/usePlatform"
import { useRecordingPreferences } from "@/hooks/useRecordingPreferences"
import { useUpdates } from "@/hooks/useUpdates"

/** How the app itself behaves, and where its files are */
export function ApplicationSettings() {
  const { storageLocations, isLoadingPreferences, loadPreferences } = useConfig();

  // Its settings also say how the app shows itself on macOS
  const dictation = useContext(DictationContext);
  const calls = useCallSettings();
  const notifications = useNotificationSettings();
  const recording = useRecordingPreferences();
  const updates = useUpdates();
  const isMac = usePlatform() === 'macos';
  const [isLoadRequested, setIsLoadRequested] = useState(false);
  // All at once, so that no row moves another one away
  const isLoading = !isLoadRequested || isLoadingPreferences || !(calls.settings || calls.error) || !(recording.preferences || recording.error)
    || !(notifications.settings || notifications.error) || (updates.updates === undefined && !updates.error);

  // Lazy load preferences on mount (only loads if not already cached)
  useEffect(() => {
    loadPreferences().then(() => setIsLoadRequested(true));
  }, [loadPreferences]);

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
        {calls.settings ? (
          <SettingsRow
            htmlFor="open-at-login"
            label="Open Tandem at login"
            description="Starts in the background, with an icon in the menu bar."
          >
            <Switch
              id="open-at-login"
              checked={calls.settings.open_at_login}
              onCheckedChange={(enabled) => calls.change('set_open_at_login', { enabled })}
            />
          </SettingsRow>
        ) : (
          <SettingsError message="Could not load whether Tandem opens at login" error={calls.error ?? ''} onRetry={calls.load} />
        )}
        {dictation?.overview?.supported && (
          <SettingsRow htmlFor="shows-in-dock" label="Show in the Dock" description="Otherwise Tandem lives only in the menu bar.">
            <Switch
              id="shows-in-dock" checked={dictation.overview.settings.shows_in_dock}
              onCheckedChange={(shows_in_dock) => dictation.changeSettings({ shows_in_dock })}
            />
          </SettingsRow>
        )}
        {notifications.settings ? (
          <SettingsRow
            htmlFor="notifications"
            label="Notifications"
            description={notifications.settings.enabled && notifications.settings.denied
              ? <span className="text-warn-ink">macOS does not show them. Allow Tandem in System Settings, Notifications.</span>
              : 'When a recording starts and when it ends.'}
          >
            <Switch
              id="notifications" aria-describedby="notifications-about"
              checked={notifications.settings.enabled} onCheckedChange={notifications.change}
            />
          </SettingsRow>
        ) : (
          <SettingsError message="Could not load the settings of the notifications" error={notifications.error ?? ''} onRetry={notifications.load} />
        )}
        {isMac && (recording.preferences ? (
          <SettingsRow
            htmlFor="keep-screen-on"
            label="Keep the screen on"
            description="It does not turn off or lock itself during a recording, so that you can read along. Uses more battery. Without this only the Mac itself stays awake."
          >
            <Switch
              id="keep-screen-on" aria-describedby="keep-screen-on-about" checked={recording.preferences.keep_screen_on ?? false}
              onCheckedChange={(keep_screen_on) => recording.savePreferences({ ...recording.preferences!, keep_screen_on })}
            />
          </SettingsRow>
        ) : (
          <SettingsError message="Could not load the recording settings" error={recording.error ?? ''} onRetry={recording.loadPreferences} />
        ))}
        {dictation && !dictation.overview && dictation.error && (
          <SettingsError message="Could not load the settings of dictation" error={dictation.error} onRetry={dictation.reload} />
        )}
        {dictation?.overview?.supported && <KeepDictationsRow settings={dictation.overview.settings} onChange={dictation.changeSettings} />}
      </SettingsGroup>

      <UpdateSettings {...updates} />

      <SettingsGroup title="Files" footer={<PrivacyPolicyLink />}>
        <FolderRow
          label="Recordings"
          path={storageLocations?.recordings ?? unknownPath}
          onOpen={() => handleOpenFolder('recordings')}
          onChange={changeRecordingsFolder}
        />
        <DataFolderRow path={storageLocations?.database ?? unknownPath} onOpen={() => handleOpenFolder('database')} />
        <FolderRow
          label="Models"
          path={storageLocations?.models ?? unknownPath}
          onOpen={() => handleOpenFolder('models')}
        />
      </SettingsGroup>
    </div>
  )
}
