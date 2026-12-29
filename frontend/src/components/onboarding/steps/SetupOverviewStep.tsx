import React, { useState } from 'react';
import { Mic, Sparkles } from 'lucide-react';
import { ClaudeSummarySettings } from '@/components/ClaudeSummarySettings';
import { useOnboarding } from '@/contexts/OnboardingContext';
import { MainButton, OnboardingContainer } from '../OnboardingContainer';
import { OnboardingRow } from '../shared';

interface SetupOverviewStepProps {
  /** Null until it is known */
  hasClaudeCode: boolean | null;
}

export function SetupOverviewStep({ hasClaudeCode }: SetupOverviewStepProps) {
  const { goNext, databaseExists } = useOnboarding();
  // Decided once: the button must not move under the pointer when the answer about Claude comes
  const [hasPlaceForClaude] = useState(hasClaudeCode !== false);

  return (
    <OnboardingContainer
      step={2}
      title="Setup overview"
      description="Tandem needs one model to write down what people say."
      footer={(
        <>
          <MainButton onClick={goNext}>Let's go</MainButton>
          {/* Off until the user turns it on, because it sends transcripts away */}
          {hasPlaceForClaude && (
            <div className="-mx-1 mt-3 min-h-0 flex-1 overflow-y-auto px-1">
              {hasClaudeCode && databaseExists && <ClaudeSummarySettings />}
            </div>
          )}
        </>
      )}
    >
      <OnboardingRow
        icon={Mic}
        title="Transcription model"
        description="Downloads next, about 670 MB. It runs on this computer."
      />
      <OnboardingRow
        icon={Sparkles}
        title="Summary model"
        description="Your choice, now or later in Settings > Summary."
      />
    </OnboardingContainer>
  );
}
