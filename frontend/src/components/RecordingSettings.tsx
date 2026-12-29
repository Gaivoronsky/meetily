import React, { useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { AudioBackendSelector } from '@/components/AudioBackendSelector';
import { DeviceSelection, SelectedDevices } from '@/components/DeviceSelection';
import { CalendarSettings } from '@/components/CalendarSettings';
import { CallSettings } from '@/components/CallSettings';
import { RecordingWindowSettings } from '@/components/RecordingWindowSettings';
import { changeRecordingsFolder, FolderRow } from '@/components/Settings/FolderRow';
import { SettingsError, SettingsGroup, SettingsLoading, SettingsRow } from '@/components/ui/settings-group';
import { Switch } from '@/components/ui/switch';
import Analytics from '@/lib/analytics';
import { toast } from 'sonner';
import { useRecordingState } from '@/contexts/RecordingStateContext';
import { useConfig } from '@/contexts/ConfigContext';
import { usePlatform } from '@/hooks/usePlatform';

export interface RecordingPreferences {
  device_selection_version: [number, number];
  save_folder: string;
  auto_save: boolean;
  file_format: string;
  preferred_mic_device: string | null;
  preferred_system_device: string | null;
  keep_screen_on: boolean;
}

export function RecordingSettings() {
  const [preferences, setPreferences] = useState<RecordingPreferences | null>(null);
  const [error, setError] = useState<string | null>(null);
  const lastSave = useRef<Promise<void>>(Promise.resolve());
  const [showRecordingNotification, setShowRecordingNotification] = useState(true);
  const { isRecording } = useRecordingState();
  const isMac = usePlatform() === 'macos';
  const {
    setSelectedDevices,
    identifySpeakersAfterRecording,
    setIdentifySpeakersAfterRecording,
  } = useConfig();

  const loadPreferences = useCallback(async () => {
    try {
      setPreferences(await invoke<RecordingPreferences>('get_recording_preferences'));
      setError(null);
    } catch (error) {
      console.error('Failed to load recording preferences:', error);
      setError(String(error));
    }
  }, []);
  useEffect(() => {
    void loadPreferences();
    // The menu bar changes the microphone too
    const listening = listen('recording-preferences-changed', () => loadPreferences());
    return () => { void listening.then((stop) => stop()); };
  }, [loadPreferences]);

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

    // Track auto-save setting change
    await Analytics.track('auto_save_recording_toggled', {
      enabled: enabled.toString()
    });
  };

  const handleDeviceChange = async (devices: SelectedDevices) => {
    if (!preferences) return;
    // Sync the in-memory selection ConfigContext exposes to the start path.
    // Without this, the picker only writes to disk (loaded into context once at
    // app mount), so a newly-chosen mic isn't honored until the next launch —
    // start keeps sending the stale launch-time device.
    setSelectedDevices(devices);
    await savePreferences({
      ...preferences,
      device_selection_version: [
        devices.micDevice !== preferences.preferred_mic_device ? 1 : preferences.device_selection_version[0],
        devices.systemDevice !== preferences.preferred_system_device ? 1 : preferences.device_selection_version[1],
      ],
      preferred_mic_device: devices.micDevice,
      preferred_system_device: devices.systemDevice
    });

    // Track default device preference changes
    // Note: Individual device selection analytics are tracked in DeviceSelection component
    await Analytics.track('default_devices_changed', {
      has_preferred_microphone: (!!devices.micDevice).toString(),
      has_preferred_system_audio: (!!devices.systemDevice).toString()
    });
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
      await Analytics.track('recording_notification_preference_changed', {
        enabled: enabled.toString()
      });
    } catch (error) {
      console.error('Failed to save notification preference:', error);
      setShowRecordingNotification(!enabled);
      toast.error('Could not change the reminder', { description: String(error) });
    }
  };

  // Choices are saved one after another. The controls are not disabled meanwhile: they would lose the keyboard focus.
  const savePreferences = (prefs: RecordingPreferences) => {
    setPreferences(prefs);
    const save = lastSave.current.then(async () => {
      try {
        await invoke('set_recording_preferences', { preferences: prefs });
      } catch (error) {
        console.error('Failed to save recording preferences:', error);
        toast.error('Could not save the recording settings', { description: String(error) });
      }
      // Also after a failure: the controls show what is stored
      try {
        const saved = await invoke<RecordingPreferences>('get_recording_preferences');
        // A newer choice contains this one and is saved next
        if (lastSave.current !== save) return;
        setPreferences(saved);
        setSelectedDevices({ micDevice: saved.preferred_mic_device, systemDevice: saved.preferred_system_device });
      } catch (error) {
        console.error('Failed to reload recording preferences:', error);
      }
    });
    lastSave.current = save;
    return save;
  };

  if (!preferences && !error) return <SettingsLoading>Loading the recording settings...</SettingsLoading>;

  return (
    <div className="space-y-5">
      {preferences && (
        <DeviceSelection
          selectedDevices={{
            micDevice: preferences.preferred_mic_device,
            systemDevice: preferences.preferred_system_device
          }}
          onDeviceChange={handleDeviceChange}
          disabled={isRecording}
          description={isRecording
            ? (
              <span role="status" aria-live="polite" className="text-warn-ink">
                Locked while a recording is in progress. To change devices, or to use one that you connect now, stop the recording.
              </span>
            )
            : 'New recordings start with these devices.'}
        />
      )}

      <RecordingWindowSettings />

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
            description={preferences.auto_save
              ? 'Transcribes the recording again in the background and labels who said what. Runs on this device; the first use downloads 36 MB.'
              : 'Requires "Save audio recordings".'}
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
        {preferences && isMac && (
          <SettingsRow
            htmlFor="keep-screen-on"
            label="Keep the screen on"
            description="It does not turn off or lock itself during a recording, so that you can read along. Uses more battery. Without this only the Mac itself stays awake."
          >
            <Switch
              id="keep-screen-on" aria-describedby="keep-screen-on-about" checked={preferences.keep_screen_on ?? false}
              onCheckedChange={(keep_screen_on) => savePreferences({ ...preferences, keep_screen_on })}
            />
          </SettingsRow>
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
      <AudioBackendSelector disabled={isRecording} />
    </div>
  );
}
