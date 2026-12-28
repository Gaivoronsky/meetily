'use client';

import React from 'react';
import { Dictations } from '@/components/Dictation/Dictations';
import { PageHeader } from '@/components/ui/page-header';

/** The same list as on Home, for the menu bar and links. During a recording Home has no place for it. */
export default function DictationsPage() {
  return (
    <div className="flex h-full flex-col">
      <PageHeader title="Home" />
      <div className="min-h-0 flex-1 overflow-y-scroll px-5 pb-6 pt-3">
        <div className="mx-auto max-w-[720px]"><Dictations /></div>
      </div>
    </div>
  );
}
