import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Mic, Volume2 } from 'lucide-react';
import { toast } from 'sonner';
import { MicrophoneTest } from '@/components/MicrophoneTest';
import { useOnboarding } from '@/contexts/OnboardingContext';
import { cn } from '@/lib/utils';
import { MainButton, OnboardingContainer } from '../OnboardingContainer';
import { PermissionRow } from '../shared';

const PERMISSIONS = {
  microphone: {
    command: 'trigger_microphone_permission',
    preferencePane: 'Privacy_Microphone',
    paneName: 'Microphone',
  },
  systemAudio: {
    command: 'trigger_system_audio_permission_command',
    preferencePane: 'Privacy_ScreenCapture',
    paneName: 'Screen & System Audio Recording',
  },
};

type Permission = keyof typeof PERMISSIONS;

export function PermissionsStep() {
  const { goToStep, setPermissionStatus, setPermissionsSkipped, permissions, completeOnboarding } = useOnboarding();
  const [pending, setPending] = useState<Permission | null>(null);

  // Permissions are requested only after a click, never on mount
  const handleAction = async (permission: Permission) => {
    const { command, preferencePane, paneName } = PERMISSIONS[permission];

    if (permissions[permission] === 'denied') {
      try {
        await invoke('open_system_settings', { preferencePane });
      } catch (error) {
        console.error('Failed to open System Settings:', error);
        toast.error('Could not open System Settings', {
          description: `Open Privacy & Security > ${paneName} and allow Meetily.`,
          duration: 15000,
        });
      }
      return;
    }

    setPending(permission);
    try {
      const granted = await invoke<boolean>(command);
      setPermissionStatus(permission, granted ? 'authorized' : 'denied');
    } catch (error) {
      console.error(`Failed to request the permission ${permission}:`, error);
      setPermissionStatus(permission, 'denied');
    } finally {
      setPending(null);
    }
  };

  // It may be allowed after a visit to System Settings. macOS does not ask a second time, it only tells the answer
  useEffect(() => {
    if (permissions.microphone !== 'denied') return;
    const check = async () => {
      try {
        if (await invoke<boolean>(PERMISSIONS.microphone.command)) setPermissionStatus('microphone', 'authorized');
      } catch (error) {
        console.error('Failed to check the microphone permission:', error);
      }
    };
    window.addEventListener('focus', check);
    return () => window.removeEventListener('focus', check);
  }, [permissions.microphone, setPermissionStatus]);

  // What follows can be left out, so the setup counts as completed here
  const complete = async (next: () => void) => {
    try {
      await completeOnboarding();
      next();
    } catch (error) {
      console.error('Failed to complete onboarding:', error);
      toast.error('Failed to complete setup', { description: 'Please try again.' });
    }
  };

  const handleSkip = async () => {
    setPermissionsSkipped(true);
    await complete(() => window.location.reload());
  };

  const allPermissionsGranted =
    permissions.microphone === 'authorized' &&
    permissions.systemAudio === 'authorized';

  const row = (permission: Permission) => ({
    status: permissions[permission],
    isPending: pending === permission,
    disabled: pending !== null,
    onAction: () => handleAction(permission),
  });

  return (
    <OnboardingContainer
      step={4}
      title="Let Meetily listen"
      description="Meetily records your microphone and the sound of the computer, only while you record or dictate."
      footer={(
        <>
          <MainButton onClick={() => complete(() => goToStep(5))} disabled={!allPermissionsGranted}>Continue</MainButton>
          {/* The only way out if access is denied. Keeps its place, so that the button does not move */}
          <button
            type="button"
            onClick={handleSkip}
            className={cn(
              'mx-auto mt-3 rounded-sm text-sm text-ink-muted hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
              allPermissionsGranted && 'invisible',
            )}
          >
            I'll do this later
          </button>
        </>
      )}
    >
      <PermissionRow
        icon={Mic}
        title="Microphone"
        description="Records your voice."
        {...row('microphone')}
      />
      {permissions.microphone === 'authorized' && <div className="pb-3 pl-10"><MicrophoneTest device={null} /></div>}
      <PermissionRow
        icon={Volume2}
        title="System audio"
        description="Records the other people in a call."
        {...row('systemAudio')}
      />
      {!allPermissionsGranted && (
        <p className="border-t border-line pt-4 text-sm text-ink-muted">
          Recording won't work without permissions. You can grant them later in System Settings.
        </p>
      )}
    </OnboardingContainer>
  );
}
