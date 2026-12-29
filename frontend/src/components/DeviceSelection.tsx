import React, { useContext, useState, useEffect } from 'react';
import { RefreshCw } from 'lucide-react';
import { MicrophoneTest } from './MicrophoneTest';
import { Button } from '@/components/ui/button';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { SettingsBlock, SettingsError, SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { DictationContext } from '@/contexts/DictationContext';
import { usePreferredMicrophone } from '@/hooks/usePreferredMicrophone';
import Analytics from '@/lib/analytics';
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

interface DeviceSelectProps {
  id: string;
  label: string;
  description: string;
  noneFound: string;
  type: AudioDevice['device_type'];
  /** All devices, or null while they are not known */
  devices: AudioDevice[] | null;
  /** Not offered, unless it is chosen already */
  hidden?: string[];
  selected: string | null;
  onChange: (optionValue: string) => void;
  disabled: boolean;
}

function DeviceSelect({
  id, label, description, noneFound, type, devices, hidden = [], selected, onChange, disabled,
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
          {options.filter(({ name }) => name === selected || !hidden.includes(name)).map((device) => (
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
  const preferredMicrophone = usePreferredMicrophone();
  // Crossed out in the settings of dictation
  const hidden = useContext(DictationContext)?.overview?.settings.hidden_microphones ?? [];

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

  const knownDevices = loading || error ? null : devices;

  return (
    <SettingsGroup
      title="Audio devices"
      description={description}
      action={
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
        description={selectedDevices.micDevice === null && preferredMicrophone
          ? `Now ${preferredMicrophone}, as chosen in Settings > Dictation`
          : 'Your voice and the room'}
        noneFound="No microphone found. Connect one, or allow Meetily to use it in the privacy settings of the system."
        type="Input"
        devices={knownDevices}
        hidden={hidden}
        selected={selectedDevices.micDevice}
        onChange={handleMicDeviceChange}
        disabled={disabled}
      />
      <SettingsBlock className="py-2"><MicrophoneTest device={selectedDevices.micDevice} disabled={disabled} /></SettingsBlock>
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
