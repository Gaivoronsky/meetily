import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Mic, Phone, Volume2 } from 'lucide-react';
import { toast } from 'sonner';
import { MicrophoneTest } from '@/components/MicrophoneTest';
import { Switch } from '@/components/ui/switch';
import { useOnboarding } from '@/contexts/OnboardingContext';
import { cn, errorText } from '@/lib/utils';
import { MainButton, OnboardingContainer } from '../OnboardingContainer';
import { OnboardingRow, PermissionRow } from '../shared';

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
  /** Allowed by a click on this page, which the test answers */
  const [isNew, setIsNew] = useState(false);
  /** Null if there is nothing to choose: on an older macOS, or if the user has decided before */
  const [offersCalls, setOffersCalls] = useState<boolean | null>(null);

  useEffect(() => {
    invoke<{ supported: boolean; chosen: boolean }>('get_call_settings')
      .then(({ supported, chosen }) => { if (supported && !chosen) setOffersCalls(true); })
      .catch((error) => console.error('Failed to load call settings:', error));
  }, []);

  // Permissions are requested only after a click, never on mount
  const handleAction = async (permission: Permission) => {
    const { command, preferencePane, paneName } = PERMISSIONS[permission];

    if (permissions[permission] === 'denied') {
      try {
        await invoke('open_system_settings', { preferencePane });
      } catch (error) {
        console.error('Failed to open System Settings:', error);
        toast.error('Could not open System Settings', {
          description: `Open Privacy & Security > ${paneName} and allow Tandem.`,
          duration: 15000,
        });
      }
      return;
    }

    setPending(permission);
    try {
      const granted = await invoke<boolean>(command);
      if (permission === 'microphone') setIsNew(granted);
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
      if (offersCalls !== null) {
        // It is also in the settings, so a failure must not hold up the setup
        await invoke('set_call_offers', { enabled: offersCalls, automatic: false })
          .catch((error) => console.error('Failed to save the choice about calls:', error));
      }
      next();
    } catch (error) {
      console.error('Failed to complete onboarding:', error);
      toast.error('Could not finish the setup', { description: errorText(error), duration: 10_000 });
    }
  };

  const handleSkip = async () => {
    setPermissionsSkipped(true);
    await complete(() => window.location.reload());
  };

  // The sound of the computer belongs to meetings. Who only dictates never needs it.
  const hasMicrophone = permissions.microphone === 'authorized';

  const row = (permission: Permission) => ({
    status: permissions[permission],
    isPending: pending === permission,
    disabled: pending !== null,
    onAction: () => handleAction(permission),
  });

  return (
    <OnboardingContainer
      step={4}
      title="Let Tandem listen"
      description="Tandem records your microphone and the sound of the computer, only while you record or dictate."
      footer={(
        <>
          <MainButton onClick={() => complete(() => goToStep(5))} disabled={!hasMicrophone}>Continue</MainButton>
          {/* The only way out if access is denied. Keeps its place, so that the button does not move */}
          <button
            type="button"
            onClick={handleSkip}
            className={cn(
              'mx-auto mt-3 rounded-sm text-sm text-ink-muted hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
              hasMicrophone && 'invisible',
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
        description="Records your voice, in meetings and dictations."
        {...row('microphone')}
      />
      {hasMicrophone && <div className="pb-3 pl-10"><MicrophoneTest device={null} startsAtOnce={isNew} /></div>}
      <PermissionRow
        icon={Volume2}
        title="System audio"
        description="Only for meetings: records the other people in a call."
        {...row('systemAudio')}
      />
      {offersCalls !== null && (
        <OnboardingRow icon={Phone} title="Offer to record calls" description="A card appears when another app uses the microphone for a call. Nothing is recorded before you click.">
          <Switch aria-label="Offer to record calls" checked={offersCalls} onCheckedChange={setOffersCalls} />
        </OnboardingRow>
      )}
      {!(hasMicrophone && permissions.systemAudio === 'authorized') && (
        <p className="border-t border-line pt-4 text-sm text-ink-muted">
          {hasMicrophone
            ? 'Without system audio a recording has only your side of a call. You can allow it later in System Settings.'
            : 'Without the microphone dictation does not work, and your voice is missing in meetings. You can allow it later in System Settings.'}
        </p>
      )}
    </OnboardingContainer>
  );
}
