import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { useOnboarding } from '@/contexts/OnboardingContext';
import { usePlatform } from '@/hooks/usePlatform';
import {
  WelcomeStep,
  PermissionsStep,
  DownloadProgressStep,
  SetupOverviewStep,
} from './steps';

interface OnboardingFlowProps {
  onComplete: () => void;
}

export function OnboardingFlow({ onComplete }: OnboardingFlowProps) {
  const { currentStep } = useOnboarding();
  const isMac = usePlatform() === 'macos';
  const [hasClaudeCode, setHasClaudeCode] = useState<boolean | null>(null);

  // Asked before step 2, whose layout depends on the answer
  useEffect(() => {
    invoke<{ installed: boolean }>('get_claude_code_status')
      .then((status) => setHasClaudeCode(status.installed))
      .catch((error) => {
        console.error('Failed to check Claude Code:', error);
        setHasClaudeCode(false);
      });
  }, []);

  // Step 1: Welcome - Introduce Meetily features
  // Step 2: Setup Overview - What is downloaded, and the offer of Claude for summaries
  // Step 3: Download Progress - Download the transcription model
  // Step 4: Permissions - Request mic + system audio (macOS only)

  return (
    <>
      {currentStep === 1 && <WelcomeStep />}
      {currentStep === 2 && <SetupOverviewStep hasClaudeCode={hasClaudeCode} />}
      {currentStep === 3 && <DownloadProgressStep />}
      {currentStep === 4 && isMac && <PermissionsStep />}
    </>
  );
}
