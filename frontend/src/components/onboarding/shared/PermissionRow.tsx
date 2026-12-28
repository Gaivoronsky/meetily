import React from 'react';
import { Check, Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import type { PermissionRowProps } from '@/types/onboarding';
import { OnboardingRow } from './OnboardingRow';

export function PermissionRow({ icon, title, description, status, isPending, disabled, onAction }: PermissionRowProps) {
  const isDenied = status === 'denied';

  return (
    <OnboardingRow
      icon={icon}
      title={title}
      description={isDenied
        ? <span className="text-danger-ink">Not allowed in System Settings.</span>
        : description}
    >
      {status === 'authorized' ? (
        <span className="flex shrink-0 items-center gap-1.5 text-sm font-medium text-brand-ink">
          <Check aria-hidden="true" className="size-4" /> Allowed
        </span>
      ) : (
        <Button
          variant="secondary"
          className="min-w-[72px] shrink-0"
          aria-label={isPending ? undefined : `${isDenied ? 'Open Settings' : 'Enable'}: ${title}`}
          onClick={onAction}
          disabled={disabled}
        >
          {isPending ? <><Loader2 className="animate-spin" /> Checking...</> : isDenied ? 'Open Settings' : 'Enable'}
        </Button>
      )}
    </OnboardingRow>
  );
}
