import React from 'react';
import { DeviceSelection, SelectedDevices } from '@/components/DeviceSelection';
import { SettingsError, SettingsGroup, SettingsLoading } from '@/components/ui/settings-group';
import { useConfig } from '@/contexts/ConfigContext';
import { useRecordingState } from '@/contexts/RecordingStateContext';
import { useRecordingPreferences } from '@/hooks/useRecordingPreferences';
import Analytics from '@/lib/analytics';

/** The microphone and the sound of the computer that recordings start with */
export function RecordingDevices() {
  const { preferences, error, loadPreferences, savePreferences } = useRecordingPreferences();
  const { isRecording } = useRecordingState();
  const { setSelectedDevices } = useConfig();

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

  if (!preferences) {
    return error ? (
      <SettingsGroup title="Audio devices">
        <SettingsError message="Could not load the recording settings" error={error} onRetry={loadPreferences} />
      </SettingsGroup>
    ) : <SettingsLoading>Loading the recording settings...</SettingsLoading>;
  }
  return (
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
  );
}
