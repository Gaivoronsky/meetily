import React from 'react';
import Link from 'next/link';
import { useSettings } from '@/contexts/SettingsContext';

/** Opens the policy of this version, which is a part of the app, behind the settings. */
export function PrivacyPolicyLink() {
  const { closeSettings } = useSettings();
  return (
    <Link
      href="/feedback?topic=PRIVACY_POLICY"
      // The help can be the page behind them already
      onClick={closeSettings}
      className="rounded-sm text-brand-ink hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
    >
      Privacy policy
    </Link>
  );
}
