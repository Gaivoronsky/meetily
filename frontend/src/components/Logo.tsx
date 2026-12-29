import React from 'react';
import { convertFileSrc } from '@tauri-apps/api/core';
import { useSettings } from '@/contexts/SettingsContext';
import { Mark } from '@/components/Mark';

interface LogoProps {
  /** Picture of the day */
  doodlePath?: string | null;
  doodleDate?: string | null;
}

/** The mark and the name of the app at the bottom of the sidebar. Opens "About". */
export default function Logo({ doodlePath, doodleDate }: LogoProps) {
  const { openSettings } = useSettings();
  const [failedSrc, setFailedSrc] = React.useState<string | null>(null);
  const doodleSrc = doodlePath && doodleDate ? `${convertFileSrc(doodlePath)}?d=${doodleDate}` : null;
  return (
    <button
      type="button"
      aria-label="About Tandem"
      onClick={() => openSettings('about')}
      className="mt-3 flex h-8 w-full shrink-0 items-center gap-2 rounded-lg px-2 text-sm font-medium text-ink-muted hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
    >
      {doodleSrc && doodleSrc !== failedSrc ? (
        // eslint-disable-next-line @next/next/no-img-element
        <img src={doodleSrc} alt="" className="-mx-[2.5px] size-6 object-contain" onError={() => setFailedSrc(doodleSrc)} />
      ) : (
        // As wide as the icons above it, and on whole pixels
        <Mark className="ml-0.5 mr-[3px]" />
      )}
      <span>Tandem</span>
    </button>
  );
}
