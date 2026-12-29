import React from 'react';
import { Cpu, Lock, Sparkles } from 'lucide-react';
import { useOnboarding } from '@/contexts/OnboardingContext';
import { LargeMark } from '@/components/Mark';
import { MainButton, OnboardingContainer } from '../OnboardingContainer';

const FEATURES = [
  { icon: Lock, title: 'Your data stays on your device unless you choose a cloud model' },
  { icon: Sparkles, title: 'Intelligent summaries & insights' },
  { icon: Cpu, title: 'Works offline, no cloud required' },
];

export function WelcomeStep() {
  const { goNext } = useOnboarding();

  return (
    <OnboardingContainer
      step={1}
      picture={<LargeMark className="mx-auto size-24" />}
      title="Welcome to Tandem"
      description="Record. Transcribe. Summarize."
      footer={(
        <>
          <MainButton onClick={goNext}>Get started</MainButton>
          <p className="pt-3 text-center text-sm text-ink-muted">Takes less than 3 minutes</p>
        </>
      )}
    >
      <ul className="space-y-4">
        {FEATURES.map(({ icon: Icon, title }) => (
          <li key={title} className="flex items-center gap-3 text-sm">
            <Icon aria-hidden="true" className="size-[18px] shrink-0 text-sky" />
            {title}
          </li>
        ))}
      </ul>
    </OnboardingContainer>
  );
}
