import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { useOnboarding } from '@/contexts/OnboardingContext';
import { readyLanguageModel } from '@/components/Dictation/languageModel';
import { usePlatform } from '@/hooks/usePlatform';
import {
  WelcomeStep,
  DictationStep,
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

  /** What could clean up dictations. Asked one step before, so that nothing moves in the last one when the answer comes */
  const [languageModel, setLanguageModel] = useState<string | null>(null);
  const isBeforeDictation = isMac && currentStep === 4;
  useEffect(() => {
    if (isBeforeDictation) void readyLanguageModel().then(setLanguageModel);
  }, [isBeforeDictation]);

  // Step 1: Welcome - Introduce Meetily features
  // Step 2: Setup Overview - What is downloaded, and the offer of Claude for summaries
  // Step 3: Download Progress - Download the transcription model
  // Step 4: Permissions - Request mic + system audio (macOS only). The setup is completed after it
  // Step 5: Dictation - A key to hold and a first try (macOS only). All of it is a choice

  return (
    <>
      {currentStep === 1 && <WelcomeStep />}
      {currentStep === 2 && <SetupOverviewStep hasClaudeCode={hasClaudeCode} />}
      {currentStep === 3 && <DownloadProgressStep />}
      {currentStep === 4 && isMac && <PermissionsStep />}
      {currentStep === 5 && isMac && <DictationStep languageModel={languageModel} />}
    </>
  );
}
