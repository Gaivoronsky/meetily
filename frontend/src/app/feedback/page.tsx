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

const groups = [
  {
    id: 'report',
    title: 'Report a problem',
    rows: [
      {
        title: 'Report a bug or suggest a feature',
        description: 'Opens the list of issues on GitHub. Everybody can read it, so leave out what was said in your meetings.',
        links: [{ label: 'Open GitHub issues', url: 'https://github.com/Zackriya-Solutions/meetily/issues/new/choose' }],
      },
    ],
  },
  {
    title: 'Community',
    rows: [
      {
        title: 'Join us on Discord',
        description: 'Ask questions, get help, and share ideas with people using and building Meetily.',
        links: [{ label: 'Join the server', url: 'https://discord.gg/crRymMQBFH' }],
      },
      {
        title: 'Find us on socials',
        description: 'Product updates and conversations with the community.',
        links: [
          { label: 'X', url: 'https://x.com/meetilyai/', icon: 'x' },
          { label: 'Reddit', url: 'https://www.reddit.com/r/meetily/', icon: 'reddit' },
          { label: 'LinkedIn', url: 'https://www.linkedin.com/company/106363062/', icon: 'linkedin' },
          { label: 'YouTube', url: 'https://www.youtube.com/@meetily', icon: 'youtube' },
        ],
      },
    ],
  },
  {
    title: 'More from Meetily',
    rows: [
      {
        title: 'Evaluating Meetily for your team?',
        description: 'Deployment and support options for using Meetily across your organization.',
        links: [{ label: 'Explore team options', url: 'https://meetily.ai/enterprise?utm_source=open-source' }],
      },
      {
        title: 'Need more from Meetily?',
        description: 'PDF and DOCX export, speaker names during the recording, and support for teams with Meetily PRO.',
        links: [{ label: 'Explore PRO', url: 'https://meetily.ai/pro?utm_source=open-source' }],
      },
    ],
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
    <SettingsGroup title="How to use Meetily">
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
              {groups.map(({ id, title, rows }) => (
                <div key={title} id={id}>
                  <SettingsGroup title={title}>
                    {rows.map((row) => (
                      <SettingsRow key={row.title} label={row.title} description={row.description}>
                        {row.links.map((link) => ('icon' in link ? (
                          <Button
                            key={link.url}
                            variant="ghost"
                            size="icon"
                            onClick={() => void openExternalLink(link.url)}
                            aria-label={link.label}
                            title={link.label}
                          >
                            <svg aria-hidden="true" focusable="false" className="!size-[18px]">
                              <use href={`/social-icons.svg#${link.icon}`} />
                            </svg>
                          </Button>
                        ) : (
                          <Button key={link.url} variant="outline" onClick={() => void openExternalLink(link.url)}>
                            {link.label}
                            <ArrowUpRight aria-hidden="true" />
                          </Button>
                        )))}
                      </SettingsRow>
                    ))}
                  </SettingsGroup>
                </div>
              ))}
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
