import React, { useEffect, useRef } from 'react';
import { ChevronLeft } from 'lucide-react';
import { Button, type ButtonProps } from '@/components/ui/button';
import { useOnboarding } from '@/contexts/OnboardingContext';
import { usePlatform } from '@/hooks/usePlatform';
import { cn } from '@/lib/utils';
import type { OnboardingContainerProps } from '@/types/onboarding';
import { ProgressBar } from './shared';

/** The panel with one step of the setup. Its title and the area around it move the window. */
export function OnboardingContainer({ step, picture, title, description, children, footer }: OnboardingContainerProps) {
  const { goPrevious } = useOnboarding();
  // Only macOS asks for permissions and has dictation, in the last two steps
  const totalSteps = usePlatform() === 'macos' ? 5 : 3;

  // The button that led here is gone
  const titleRef = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (step > 1) titleRef.current?.focus();
  }, [step]);

  return (
    <div data-tauri-drag-region className="flex h-screen items-center justify-center bg-surface p-3">
      <main className="flex h-full max-h-[600px] w-full max-w-[480px] flex-col rounded-3xl border border-line-strong bg-card p-7 [@media(max-height:640px)]:p-5">
        {step > 1 && (
          <div className="-ml-2 mb-3 flex items-center gap-2">
            <Button variant="ghost" size="icon" className="shrink-0" onClick={goPrevious} aria-label="Back" title="Back">
              <ChevronLeft className="!size-4" />
            </Button>
            <ProgressBar value={((step - 1) / totalSteps) * 100} label={`Step ${step} of ${totalSteps}`} />
          </div>
        )}
        <header data-tauri-drag-region="deep" className={cn(step === 1 && 'pt-[8%] text-center [@media(max-height:640px)]:pt-0')}>
          {picture && <div className="mb-5">{picture}</div>}
          <h1 ref={titleRef} tabIndex={-1} className="text-2xl font-semibold outline-none">{title}</h1>
          <p className="mt-1 text-sm text-ink-muted">{description}</p>
        </header>
        <div className="-mx-1 my-auto min-h-0 overflow-y-auto px-1 py-2 [@media(max-height:640px)]:py-0">{children}</div>
        {footer}
      </main>
    </div>
  );
}

/** The one main action of a step. */
export function MainButton({ className, ...props }: ButtonProps) {
  return (
    <Button
      className={cn('h-[52px] w-full shrink-0 rounded-xl bg-sky text-lg font-medium text-black', className)}
      {...props}
    />
  );
}
