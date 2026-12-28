import React from 'react';
import type { LucideIcon } from 'lucide-react';

interface OnboardingRowProps {
  icon: LucideIcon;
  title: string;
  description: React.ReactNode;
  /** A state or a button on the right */
  children?: React.ReactNode;
}

export function OnboardingRow({ icon: Icon, title, description, children }: OnboardingRowProps) {
  return (
    <div className="flex items-center gap-4 border-t border-line py-3 first:border-t-0">
      <Icon aria-hidden="true" className="size-6 shrink-0 text-sky" strokeWidth={1.75} />
      <div className="min-w-0 flex-1">
        <h2 className="text-sm font-semibold">{title}</h2>
        <div className="text-sm text-ink-muted">{description}</div>
      </div>
      {children}
    </div>
  );
}
