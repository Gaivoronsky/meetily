import React from 'react';
import { convertFileSrc } from '@tauri-apps/api/core';
import { useSettings } from '@/contexts/SettingsContext';

interface LogoProps {
  /** Picture of the day */
  doodlePath?: string | null;
  doodleDate?: string | null;
}

/** The name of the app at the bottom of the sidebar. Opens "About". */
export default function Logo({ doodlePath, doodleDate }: LogoProps) {
  const { openSettings } = useSettings();
  const [failedSrc, setFailedSrc] = React.useState<string | null>(null);
  const doodleSrc = doodlePath && doodleDate ? `${convertFileSrc(doodlePath)}?d=${doodleDate}` : null;
  return (
    <button
      type="button"
      aria-label="About Meetily"
      onClick={() => openSettings('about')}
      className="mt-3 flex h-8 w-full shrink-0 items-center gap-2 rounded-lg px-2 text-sm font-semibold text-white/80 hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
    >
      {/* eslint-disable-next-line @next/next/no-img-element */}
      <img
        src={doodleSrc && doodleSrc !== failedSrc ? doodleSrc : '/logo-collapsed.png'}
        alt=""
        className="-mx-[2.5px] size-6 object-contain"
        onError={() => setFailedSrc(doodleSrc)}
      />
      <span>Meetily</span>
    </button>
  );
}
