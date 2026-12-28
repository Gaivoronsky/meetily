import React from 'react';
import { Mic, RefreshCw, Volume2 } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { useIsLinux } from '@/hooks/usePlatform';
import { cn } from '@/lib/utils';

interface PermissionWarningProps {
  hasMicrophone: boolean;
  hasSystemAudio: boolean;
  onRecheck: () => void;
  isRechecking?: boolean;
}

async function openSystemSettings(preferencePane: string) {
  try {
    await invoke('open_system_settings', { preferencePane });
  } catch (error) {
    console.error('Failed to open system settings:', error);
    toast.error('Could not open System Settings', { description: String(error) });
  }
}

/** Says which audio devices were not found, and what to do about it. */
export function PermissionWarning({ hasMicrophone, hasSystemAudio, onRecheck, isRechecking = false }: PermissionWarningProps) {
  const isLinux = useIsLinux();

  // Permissions are not needed on Linux
  if (isLinux || (hasMicrophone && hasSystemAudio)) return null;

  const isMacOS = navigator.userAgent.includes('Mac');

  return (
    <SettingsGroup
      title={hasMicrophone || hasSystemAudio ? 'Not everything can be recorded' : 'Nothing can be recorded yet'}
      action={(
        <Button variant="outline" size="sm" onClick={onRecheck} disabled={isRechecking}>
          <RefreshCw className={cn(isRechecking && 'animate-spin')} /> Recheck
        </Button>
      )}
    >
      {!hasMicrophone && (
        <SettingsRow
          icon={<Mic className="size-4 shrink-0 text-warn-ink" />}
          label="No microphone found"
          description="Check that it is connected, that Meetily is allowed to use it, and that no other app has taken it over."
        >
          {isMacOS && (
            <Button variant="secondary" onClick={() => openSystemSettings('Privacy_Microphone')}>Open microphone settings</Button>
          )}
        </SettingsRow>
      )}
      {!hasSystemAudio && (
        <SettingsRow
          icon={<Volume2 className="size-4 shrink-0 text-warn-ink" />}
          label="System audio is not available"
          description={isMacOS
            ? 'Without it the other people in a call are not recorded. Allow screen recording for Meetily, or install a virtual audio device such as BlackHole 2ch and set it up in Audio MIDI Setup.'
            : 'Without it the other people in a call are not recorded.'}
        >
          {isMacOS && (
            <Button variant="secondary" onClick={() => openSystemSettings('Privacy_ScreenCapture')}>Open screen recording settings</Button>
          )}
        </SettingsRow>
      )}
    </SettingsGroup>
  );
}
