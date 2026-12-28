'use client';

import { ArrowUpRight, ChevronLeft } from 'lucide-react';
import { useRouter } from 'next/navigation';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { PageHeader } from '@/components/ui/page-header';
import { SettingsGroup, SettingsRow } from '@/components/ui/settings-group';

const groups = [
  {
    title: 'Feedback and help',
    rows: [
      {
        title: 'Report a bug or suggest a feature',
        description: 'Your feedback on GitHub helps shape Meetily.',
        links: [{ label: 'Open GitHub issues', url: 'https://github.com/Zackriya-Solutions/meetily/issues/new/choose' }],
      },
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

export default function HelpPage() {
  const router = useRouter();

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title="Help"
        className="pl-3"
        leading={(
          <Button variant="ghost" size="icon" onClick={() => router.back()} aria-label="Back" title="Back">
            <ChevronLeft className="!size-4" />
          </Button>
        )}
      />
      <div className="min-h-0 flex-1 overflow-y-auto px-6 pb-8 pt-4">
        <div className="mx-auto max-w-[640px] space-y-7">
          {groups.map(({ title, rows }) => (
            <SettingsGroup key={title} title={title}>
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
          ))}
        </div>
      </div>
    </div>
  );
}
