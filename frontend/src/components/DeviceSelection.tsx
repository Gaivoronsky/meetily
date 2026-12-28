import React, { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { RefreshCw } from 'lucide-react';
import { AudioLevelMeter } from './AudioLevelMeter';
import { Button } from '@/components/ui/button';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { SettingsBlock, SettingsError, SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import Analytics from '@/lib/analytics';
import { toast } from 'sonner';
import {
  AudioDevice,
  SelectedDevices,
  decodeDeviceOption,
  deviceLabel,
  encodeDeviceOption,
  fetchAudioDevices,
  isDeviceAvailable,
  cachedDeviceLabel,
} from '@/lib/audioDevices';

export type { AudioDevice, SelectedDevices };

export interface AudioLevelData {
  device_name: string;
  device_type: string;
  rms_level: number;
  peak_level: number;
  is_active: boolean;
}

export interface AudioLevelUpdate {
  timestamp: number;
  levels: AudioLevelData[];
}

/**
 * The test of microphones. Off, because src-tauri/src/audio/simple_level_monitor.rs sends invented levels:
 * a microphone that does not work would pass.
 */
const LEVEL_TEST_ENABLED: boolean = false;

interface DeviceSelectProps {
  id: string;
  label: string;
  description: string;
  noneFound: string;
  type: AudioDevice['device_type'];
  /** All devices, or null while they are not known */
  devices: AudioDevice[] | null;
  selected: string | null;
  onChange: (optionValue: string) => void;
  disabled: boolean;
}

function DeviceSelect({
  id, label, description, noneFound, type, devices, selected, onChange, disabled,
}: DeviceSelectProps) {
  const options = devices?.filter((device) => device.device_type === type) ?? [];
  const isListed = selected === null || isDeviceAvailable(options, type, selected);
  const problem = !devices ? null
    : !isListed ? `Not connected.${disabled ? '' : ' Choose another device.'}`
    : options.length === 0 ? noneFound
    : null;

  return (
    <SettingsRow
      htmlFor={id}
      label={label}
      description={problem ? <span className="text-warn-ink">{problem}</span> : description}
    >
      <Select value={encodeDeviceOption(selected)} onValueChange={onChange} disabled={disabled}>
        <SelectTrigger id={id} aria-describedby={`${id}-about`} className="w-56">
          <SelectValue />
        </SelectTrigger>
        <SelectContent align="end">
          <SelectItem value={encodeDeviceOption(null)}>System default</SelectItem>
          {selected !== null && !isListed && (
            <SelectItem value={encodeDeviceOption(selected)}>
              {cachedDeviceLabel(selected)}{devices && ' (unavailable)'}
            </SelectItem>
          )}
          {options.map((device) => (
            <SelectItem key={device.name} value={encodeDeviceOption(device.name)}>{deviceLabel(device)}</SelectItem>
          ))}
        </SelectContent>
      </Select>
    </SettingsRow>
  );
}

interface DeviceSelectionProps {
  selectedDevices: SelectedDevices;
  onDeviceChange: (devices: SelectedDevices) => void;
  disabled?: boolean;
  description?: React.ReactNode;
}

export function DeviceSelection({ selectedDevices, onDeviceChange, disabled = false, description }: DeviceSelectionProps) {
  const [devices, setDevices] = useState<AudioDevice[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [audioLevels, setAudioLevels] = useState<Map<string, AudioLevelData>>(new Map());
  const [isMonitoring, setIsMonitoring] = useState(false);

  const inputDevices = devices.filter(device => device.device_type === 'Input');

  // Fetch available audio devices
  const fetchDevices = async () => {
    try {
      setDevices(await fetchAudioDevices());
      setError(null);
    } catch (err) {
      console.error('Failed to fetch audio devices:', err);
      setError(String(err));
    } finally {
      setLoading(false);
      setRefreshing(false);
    }
  };

  // Load devices on component mount
  useEffect(() => {
    fetchDevices();
  }, []);

  // Set up audio level event listener
  useEffect(() => {
    const listening = listen<AudioLevelUpdate>('audio-levels', ({ payload }) => {
      setAudioLevels(new Map(payload.levels.map((level) => [level.device_name, level])));
    });

    return () => {
      void listening.then((stop) => stop());
      // Stop monitoring when component unmounts
      if (isMonitoring) {
        stopAudioLevelMonitoring();
      }
    };
  }, [isMonitoring]);

  // Handle device refresh
  const handleRefresh = async () => {
    setRefreshing(true);
    await fetchDevices();
  };

  const labelFor = (id: string) => {
    const match = devices.find(d => d.name === id);
    return match ? deviceLabel(match) : id;
  };

  // Helper function to detect device category and Bluetooth status
  const getDeviceMetadata = (deviceName: string | null) => {
    if (deviceName === null) return { isBluetooth: false, category: 'default' };
    const nameLower = deviceName.toLowerCase();

    // Detect if it's Bluetooth
    const isBluetooth = nameLower.includes('airpods')
      || nameLower.includes('bluetooth')
      || nameLower.includes('wireless')
      || nameLower.includes('wh-')  // Sony WH-* series
      || nameLower.includes('bt ');

    // Categorize device
    let category = 'wired';
    if (nameLower.includes('airpods')) {
      category = 'airpods';
    } else if (isBluetooth) {
      category = 'bluetooth';
    }

    return { isBluetooth, category };
  };

  // Handle microphone device selection
  const handleMicDeviceChange = (optionValue: string) => {
    const deviceName = decodeDeviceOption(optionValue);
    if (deviceName === undefined) return;
    const newDevices = {
      ...selectedDevices,
      micDevice: deviceName
    };
    onDeviceChange(newDevices);

    // Track device selection analytics with enhanced metadata
    const metadata = getDeviceMetadata(deviceName === null ? null : labelFor(deviceName));
    Analytics.track('microphone_selected', {
      device_category: metadata.category,
      is_bluetooth: metadata.isBluetooth.toString(),
      has_system_audio: (!!selectedDevices.systemDevice).toString()
    }).catch(err => console.error('Failed to track microphone selection:', err));
  };

  // Handle system audio device selection
  const handleSystemDeviceChange = (optionValue: string) => {
    const deviceName = decodeDeviceOption(optionValue);
    if (deviceName === undefined) return;
    const newDevices = {
      ...selectedDevices,
      systemDevice: deviceName
    };
    onDeviceChange(newDevices);

    // Track device selection analytics with enhanced metadata
    const metadata = getDeviceMetadata(deviceName === null ? null : labelFor(deviceName));
    Analytics.track('system_audio_selected', {
      device_category: metadata.category,
      is_bluetooth: metadata.isBluetooth.toString(),
      has_microphone: (!!selectedDevices.micDevice).toString()
    }).catch(err => console.error('Failed to track system audio selection:', err));
  };

  const startAudioLevelMonitoring = async () => {
    try {
      // Only monitor input devices for now (microphones)
      await invoke('start_audio_level_monitoring', { deviceNames: inputDevices.map(device => device.name) });
      setIsMonitoring(true);
    } catch (err) {
      console.error('Failed to start audio level monitoring:', err);
      toast.error('Could not test the microphones', { description: String(err) });
    }
  };

  const stopAudioLevelMonitoring = async () => {
    try {
      await invoke('stop_audio_level_monitoring');
      setIsMonitoring(false);
      setAudioLevels(new Map());
    } catch (err) {
      console.error('Failed to stop audio level monitoring:', err);
    }
  };

  const knownDevices = loading || error ? null : devices;

  return (
    <SettingsGroup
      title="Audio devices"
      description={description}
      action={
        <div className="flex items-center gap-1">
          {LEVEL_TEST_ENABLED && (
            <Button
              variant="ghost"
              size="sm"
              onClick={isMonitoring ? stopAudioLevelMonitoring : startAudioLevelMonitoring}
              disabled={disabled || inputDevices.length === 0}
            >
              {isMonitoring ? 'Stop test' : 'Test microphones'}
            </Button>
          )}
          <Button
            variant="ghost"
            size="icon"
            className="size-6"
            title="Refresh the devices"
            aria-label="Refresh the devices"
            onClick={handleRefresh}
            disabled={refreshing || disabled}
          >
            <RefreshCw className={refreshing ? 'animate-spin' : undefined} />
          </Button>
        </div>
      }
    >
      {error && (
        <SettingsError
          message="Could not load the audio devices. Check the sound settings of the system."
          error={error}
          onRetry={handleRefresh}
        />
      )}
      <DeviceSelect
        id="mic-selection"
        label="Microphone"
        description="Your voice and the room"
        noneFound="No microphone found. Connect one, or allow Meetily to use it in the privacy settings of the system."
        type="Input"
        devices={knownDevices}
        selected={selectedDevices.micDevice}
        onChange={handleMicDeviceChange}
        disabled={disabled}
      />
      {isMonitoring && (
        <SettingsBlock className="space-y-2">
          {inputDevices.map((device) => {
            const level = audioLevels.get(device.name);
            return (
              <div key={device.name} className="flex items-center justify-between gap-4 text-xs text-ink-muted">
                <span className="truncate">{deviceLabel(device)}</span>
                <AudioLevelMeter
                  label={`Level of ${deviceLabel(device)}`}
                  rmsLevel={level?.rms_level ?? 0}
                  peakLevel={level?.peak_level ?? 0}
                />
              </div>
            );
          })}
        </SettingsBlock>
      )}
      <DeviceSelect
        id="system-selection"
        label="System audio"
        description="Calls and other sound of this computer"
        noneFound="No devices for system audio found"
        type="Output"
        devices={knownDevices}
        selected={selectedDevices.systemDevice}
        onChange={handleSystemDeviceChange}
        disabled={disabled}
      />
    </SettingsGroup>
  );
}
