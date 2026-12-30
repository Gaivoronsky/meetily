'use client';

import React, { Suspense, useEffect } from 'react';
import { ArrowUpRight, ChevronLeft, ChevronRight } from 'lucide-react';
import Link from 'next/link';
import { useRouter, useSearchParams } from 'next/navigation';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { PageHeader } from '@/components/ui/page-header';
import { SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { usePlatform } from '@/hooks/usePlatform';
import { HELP_TOPICS } from '@/lib/help';
import { HelpDocument } from './HelpDocument';

const REPORTS = [
  {
    title: 'In Tandem',
    description: 'Say what you did and what happened. Everybody can read what you write on GitHub, so leave out what was said in your meetings.',
    link: { label: 'Open the issues of Tandem', url: 'https://github.com/Gaivoronsky/tandem/issues' },
  },
  {
    title: 'In Meetily too',
    description: 'Tandem grew out of Meetily, whose makers do not support Tandem. If Meetily itself has the same problem, look into its list on GitHub. Everybody can read what you write there.',
    link: { label: 'Open the issues of Meetily', url: 'https://github.com/Zackriya-Solutions/meetily/issues' },
  },
];

async function openExternalLink(url: string) {
  try {
    await invoke('open_external_url', { url });
  } catch (error) {
    console.error('Failed to open feedback link:', error);
    toast.error('Could not open this link. Please check your default browser and try again.');
  }
}

function Topics() {
  const isMac = usePlatform() === 'macos';
  return (
    <SettingsGroup title="How to use Tandem">
      {HELP_TOPICS.filter(({ isMacOnly }) => isMac || !isMacOnly).map(({ id, title, description }) => (
        // The whole row is the link
        <SettingsRow
          key={id} description={description} className="relative"
          label={(
            <Link
              href={`/feedback?topic=${id}`}
              className="after:absolute after:-inset-x-2 after:inset-y-1 after:rounded-md hover:after:bg-hover focus-visible:outline-none focus-visible:after:ring-2 focus-visible:after:ring-ring"
            >
              {title}
            </Link>
          )}
        >
          <ChevronRight aria-hidden="true" className="size-4 text-ink-faint" />
        </SettingsRow>
      ))}
    </SettingsGroup>
  );
}

function Help() {
  const router = useRouter();
  const params = useSearchParams();
  const topic = HELP_TOPICS.find(({ id }) => id === params.get('topic'));
  // The menu bar has an item of its own for it
  const wantsReport = params.get('part') === 'report';
  useEffect(() => {
    if (!topic && wantsReport) document.getElementById('report')?.scrollIntoView();
  }, [topic, wantsReport]);

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title={topic?.title ?? 'Help'}
        className="pl-3"
        leading={(
          <Button variant="ghost" size="icon" onClick={() => router.back()} aria-label="Back" title="Back">
            <ChevronLeft className="!size-4" />
          </Button>
        )}
      />
      <div key={topic?.id ?? 'all'} className="min-h-0 flex-1 overflow-y-auto px-6 pb-8 pt-4">
        <div className="mx-auto max-w-[640px] space-y-7">
          {topic ? (
            <HelpDocument topic={topic.id} part={params.get('part')} onLink={openExternalLink} />
          ) : (
            <>
              <Topics />
              <div id="report">
                <SettingsGroup title="Report a problem">
                  {REPORTS.map(({ title, description, link }) => (
                    <SettingsRow key={title} label={title} description={description}>
                      {link && (
                        <Button variant="outline" onClick={() => void openExternalLink(link.url)}>
                          {link.label}
                          <ArrowUpRight aria-hidden="true" />
                        </Button>
                      )}
                    </SettingsRow>
                  ))}
                </SettingsGroup>
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  );
}

export default function HelpPage() {
  return <Suspense><Help /></Suspense>;
}
