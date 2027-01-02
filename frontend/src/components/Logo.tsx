import React from 'react';
import { useSettings } from '@/contexts/SettingsContext';
import { Mark } from '@/components/Mark';

/** The mark and the name of the app at the bottom of the sidebar. Opens "About". */
export default function Logo() {
  const { openSettings } = useSettings();
  return (
    <button
      type="button"
      aria-label="About Tandem"
      onClick={() => openSettings('about')}
      className="mt-3 flex h-8 w-full shrink-0 items-center gap-2 rounded-lg px-2 text-sm font-medium text-ink-muted hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
    >
      {/* As wide as the icons above it, and on whole pixels */}
      <Mark className="ml-0.5 mr-[3px]" />
      <span>Tandem</span>
    </button>
  );
}
