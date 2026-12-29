import React, { useEffect, useRef } from 'react';
import * as DialogPrimitive from '@radix-ui/react-dialog';
import { invoke } from '@tauri-apps/api/core';
import { AudioLines, Boxes, FlaskConical, Info, MessageSquareText, Mic, SlidersHorizontal, Sparkles, X, type LucideIcon } from 'lucide-react';
import { About } from '@/components/About';
import { BetaSettings } from '@/components/BetaSettings';
import { ClaudeSettings } from '@/components/ClaudeSettings';
import { DictationSettings } from '@/components/DictationSettings';
import { Listener } from '@/components/Listener';
import { ModelLibrary } from '@/components/ModelLibrary';
import { PreferenceSettings } from '@/components/PreferenceSettings';
import { RecordingSettings } from '@/components/RecordingSettings';
import { SummaryModelSettings } from '@/components/SummaryModelSettings';
import { TranscriptSettings } from '@/components/TranscriptSettings';
import { IconTile } from '@/components/ui/icon-tile';
import { DialogOverlay } from '@/components/ui/dialog';
import { useConfig } from '@/contexts/ConfigContext';
import { useSettings, type SettingsSection } from '@/contexts/SettingsContext';
import { ignoreMessages, useReturnFocus } from '@/hooks/useReturnFocus';
import { cn } from '@/lib/utils';

const SECTIONS: Array<Array<{ id: SettingsSection; label: string; icon: LucideIcon | null }>> = [
  [
    { id: 'general', label: 'General', icon: SlidersHorizontal },
    { id: 'dictation', label: 'Dictation', icon: MessageSquareText },
    { id: 'recording', label: 'Recording', icon: Mic },
  ],
  [
    { id: 'transcription', label: 'Transcription', icon: AudioLines },
    { id: 'summary', label: 'Summary', icon: Sparkles },
    { id: 'models', label: 'Models', icon: Boxes },
    { id: 'claude', label: 'Claude', icon: null },
  ],
  [
    { id: 'beta', label: 'Beta', icon: FlaskConical },
  ],
];

function Transcription() {
  const { transcriptModelConfig, setTranscriptModelConfig } = useConfig();

  useEffect(() => {
    invoke<{ provider?: string; model?: string; apiKey?: string | null } | null>('api_get_transcript_config')
      .then((config) => {
        if (!config) return;
        setTranscriptModelConfig({
          provider: (config.provider || 'localWhisper') as typeof transcriptModelConfig.provider,
          model: config.model || 'large-v3',
          apiKey: config.apiKey || null,
        });
      })
      .catch((error) => console.error('Failed to load transcript config:', error));
  }, [setTranscriptModelConfig]);

  return (
    <TranscriptSettings
      transcriptModelConfig={transcriptModelConfig}
      setTranscriptModelConfig={setTranscriptModelConfig}
    />
  );
}

function SectionContent({ section }: { section: SettingsSection }) {
  switch (section) {
    case 'general': return <PreferenceSettings />;
    case 'dictation': return <DictationSettings />;
    case 'recording': return <RecordingSettings />;
    case 'transcription': return <Transcription />;
    case 'summary': return <SummaryModelSettings />;
    case 'models': return <ModelLibrary />;
    case 'claude': return <ClaudeSettings />;
    case 'beta': return <BetaSettings />;
    case 'about': return <About />;
  }
}

export function SettingsDialog() {
  const { section, openSettings, closeSettings } = useSettings();
  // The content stays while the dialog fades out
  const lastSection = useRef<SettingsSection>('general');
  if (section) lastSection.current = section;
  const shown = lastSection.current;
  const { onOpenAutoFocus, onCloseAutoFocus } = useReturnFocus();

  const item = (id: SettingsSection, label: string, icon: LucideIcon | null) => (
    <button
      key={id}
      type="button"
      aria-current={shown === id ? 'page' : undefined}
      onClick={() => openSettings(id)}
      className={cn(
        'mb-px flex h-8 w-full items-center gap-2 rounded-lg px-2 text-left text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
        shown === id ? 'bg-raised text-ink' : 'text-ink-muted hover:bg-hover hover:text-ink',
      )}
    >
      {icon ? <IconTile icon={icon} color="grey" /> : <Listener className="size-[19px]" />}
      {label}
    </button>
  );

  return (
    <DialogPrimitive.Root open={section !== null} onOpenChange={(open) => { if (!open) closeSettings(); }}>
      <DialogPrimitive.Portal>
        <DialogOverlay />
        <DialogPrimitive.Content
          aria-describedby={undefined}
          onOpenAutoFocus={(event) => {
            onOpenAutoFocus();
            // Not the first item: it is not the open one if another section was asked for
            event.preventDefault();
            (event.currentTarget as HTMLElement).focus();
          }}
          onCloseAutoFocus={onCloseAutoFocus}
          onInteractOutside={ignoreMessages}
          className="fixed inset-0 z-50 m-auto flex h-[calc(100%-96px)] max-h-[680px] w-[calc(100%-96px)] max-w-[880px] overflow-hidden rounded-2xl border border-line-strong bg-modal text-ink shadow-float focus:outline-none data-[state=open]:animate-in data-[state=closed]:animate-out data-[state=closed]:fade-out-0 data-[state=open]:fade-in-0 data-[state=closed]:zoom-out-95 data-[state=open]:zoom-in-95"
        >
          <nav aria-label="Settings" className="flex w-[196px] shrink-0 flex-col overflow-y-auto p-2.5">
            <DialogPrimitive.Title className="px-2 pb-2.5 pt-1.5 text-sm font-semibold">Settings</DialogPrimitive.Title>
            {SECTIONS.map((group) => (
              <div key={group[0].id} className="mb-3">
                {group.map(({ id, label, icon }) => item(id, label, icon))}
              </div>
            ))}
            <div className="flex-1" />
            {item('about', 'About Meetily', Info)}
          </nav>
          {/* The content scrolls below the close button and fades out at the top edge */}
          <div className="flex min-w-0 flex-1 flex-col pt-8">
            <div
              key={shown}
              className="flex-1 overflow-y-scroll pb-6 pl-3 pr-3.5 pt-3 [mask-image:linear-gradient(transparent,black_12px)]"
            >
              <SectionContent section={shown} />
            </div>
          </div>
          <DialogPrimitive.Close className="absolute right-[15px] top-[15px] rounded-sm p-0.5 text-ink-muted hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
            <X className="size-4" />
            <span className="sr-only">Close</span>
          </DialogPrimitive.Close>
        </DialogPrimitive.Content>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  );
}
