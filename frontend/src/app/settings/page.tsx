'use client';

import { useEffect } from 'react';
import { useRouter } from 'next/navigation';
import { useSettings } from '@/contexts/SettingsContext';

/** The settings are a dialog. This address opens it over the home page. */
export default function SettingsPage() {
  const router = useRouter();
  const { openSettings } = useSettings();

  useEffect(() => {
    openSettings();
    router.replace('/');
  }, [openSettings, router]);

  return null;
}
