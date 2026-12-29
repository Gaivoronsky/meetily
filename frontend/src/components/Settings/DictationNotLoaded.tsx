import React from 'react';
import { SettingsError, SettingsGroup, SettingsLoading } from '@/components/ui/settings-group';
import { useDictation } from '@/contexts/DictationContext';

/** In the place of settings of dictation that are not there yet, or could not be loaded */
export function DictationNotLoaded() {
  const { error, reload } = useDictation();
  return error
    ? <SettingsGroup><SettingsError message="Could not load the settings of dictation" error={error} onRetry={reload} /></SettingsGroup>
    : <SettingsLoading>Loading...</SettingsLoading>;
}
