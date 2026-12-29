import React, { useEffect, useRef } from 'react';
import * as DialogPrimitive from '@radix-ui/react-dialog';
import { invoke } from '@tauri-apps/api/core';
import { X } from 'lucide-react';
import { About } from '@/components/About';
import { AgentSettings } from '@/components/AgentSettings';
import { ClaudeSettings } from '@/components/ClaudeSettings';
import { Listener } from '@/components/Listener';
import { ModelLibrary } from '@/components/ModelLibrary';
import { RecordingSettings } from '@/components/RecordingSettings';
import { AppearanceSettings } from '@/components/Settings/AppearanceSettings';
import { ApplicationSettings } from '@/components/Settings/ApplicationSettings';
import { OtherSettings } from '@/components/Settings/OtherSettings';
import { ABOUT_SECTION, ALL_SECTIONS, FIRST_SECTION, SECTION_GROUPS, type SectionItem, type SettingsSection } from '@/components/Settings/sections';
import { ShortcutSettings } from '@/components/Settings/ShortcutSettings';
import { SoundSettings } from '@/components/Settings/SoundSettings';
import { TextInputSettings } from '@/components/Settings/TextInputSettings';
import { SummaryModelSettings } from '@/components/SummaryModelSettings';
import { TranscriptSettings } from '@/components/TranscriptSettings';
import { IconTile } from '@/components/ui/icon-tile';
import { DialogOverlay } from '@/components/ui/dialog';
import { useConfig } from '@/contexts/ConfigContext';
import { useDictation } from '@/contexts/DictationContext';
import { useSettings } from '@/contexts/SettingsContext';
import { ignoreMessages, useReturnFocus } from '@/hooks/useReturnFocus';
import { cn } from '@/lib/utils';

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
    case 'appearance': return <AppearanceSettings />;
    case 'sound': return <SoundSettings />;
    case 'shortcuts': return <ShortcutSettings />;
    case 'application': return <ApplicationSettings />;
    case 'models': return <ModelLibrary />;
    case 'recording': return <RecordingSettings />;
    case 'transcription': return <Transcription />;
    case 'summary': return <SummaryModelSettings />;
    case 'text-input': return <TextInputSettings />;
    case 'agents': return <AgentSettings />;
    case 'claude': return <ClaudeSettings />;
    case 'other': return <OtherSettings />;
    case 'about': return <About />;
  }
}

export function SettingsDialog() {
  const { section, openSettings, closeSettings } = useSettings();
  // The content stays while the dialog fades out
  const lastSection = useRef<SettingsSection>(FIRST_SECTION);
  if (section) lastSection.current = section;
  // Until it is known, as on a Mac: nothing moves then
  const isMac = useDictation().overview?.supported !== false;
  const isThere = ({ isMacOnly }: SectionItem) => isMac || !isMacOnly;
  const shown = ALL_SECTIONS.find((each) => each.id === lastSection.current && isThere(each))?.id ?? FIRST_SECTION;
  const { onOpenAutoFocus, onCloseAutoFocus } = useReturnFocus();

  const item = ({ id, label, icon }: SectionItem) => (
    <button
      key={id}
      type="button"
      aria-current={shown === id ? 'page' : undefined}
      onClick={() => openSettings(id)}
      className={cn(
        'mb-px flex h-8 w-full shrink-0 items-center gap-2 rounded-lg px-2 text-left text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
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
          <nav aria-label="Settings" className="flex w-[196px] shrink-0 flex-col p-2.5">
            <DialogPrimitive.Title className="px-2 pb-2.5 pt-1.5 text-sm font-semibold">Settings</DialogPrimitive.Title>
            {/* Scrolls in a small window, with "About" always below it. Larger than its content, or it would cut the rings of the focus */}
            <div className="-mx-2.5 -mt-1 mb-1 min-h-0 flex-1 overflow-y-auto px-2.5 pt-1">
              {SECTION_GROUPS.map(({ name, items }) => (
                <div key={items[0].id} role={name && 'group'} aria-labelledby={name && `settings-${name}`} className="mb-3">
                  {name && <h3 id={`settings-${name}`} className="px-2 pb-1 text-xs font-medium text-ink-muted">{name}</h3>}
                  {items.filter(isThere).map(item)}
                </div>
              ))}
            </div>
            {item(ABOUT_SECTION)}
          </nav>
          {/* The content scrolls below the close button and fades out at the top edge */}
          <div className="flex min-w-0 flex-1 flex-col pt-8">
            <div
              // Another section starts at its top
              key={shown}
              className="flex-1 animate-in overflow-y-scroll pb-6 pl-3 pr-3.5 pt-3 duration-150 ease-out fade-in [mask-image:linear-gradient(transparent,black_12px)]"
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
