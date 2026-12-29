import React from 'react';
import { RecordingWindowSettings } from '@/components/RecordingWindowSettings';
import { ThemePicker } from '@/components/Settings/ThemePicker';
import { SettingsGroup, SettingsRow } from '@/components/ui/settings-group';

export function AppearanceSettings() {
  return (
    <div className="space-y-5">
      <SettingsGroup>
        <SettingsRow label="Theme" description="Auto follows the system"><ThemePicker /></SettingsRow>
      </SettingsGroup>
      <RecordingWindowSettings />
    </div>
  );
}
