import React, { useEffect, useState } from 'react';
import { AudioLines, Mic } from 'lucide-react';
import { useConfig } from '@/contexts/ConfigContext';
import { useSettings } from '@/contexts/SettingsContext';
import type { MeetingCard } from '@/hooks/useMeetingCards';
import { cachedDeviceLabel } from '@/lib/audioDevices';
import { meetingLength, thisWeek } from '@/lib/time';
import { languageForModel, selectedLanguages, TinyAsrAPI } from '@/lib/tinyasr';

const languageNames = new Intl.DisplayNames(['en'], { type: 'language' });

const ENGINES: Record<string, string> = { localWhisper: 'Whisper', parakeet: 'Parakeet', tinyasr: 'TinyASR' };

/** The engine and the language that the next recording will use. */
function useTranscription(): { engine: string; language: string } {
  const { transcriptModelConfig: { provider, model }, selectedLanguage } = useConfig();
  const [languages, setLanguages] = useState<string[]>([]);

  // Each TinyASR model supports only its own languages
  useEffect(() => {
    if (provider !== 'tinyasr') return;
    TinyAsrAPI.getAvailableModels()
      .then((models) => setLanguages(models.find(({ name }) => name === model)?.languages ?? []))
      .catch((error) => console.error('Failed to load TinyASR languages:', error));
  }, [provider, model]);

  const preference = languageForModel(selectedLanguage, { provider, languages });
  return {
    engine: ENGINES[provider] ?? provider,
    language: preference === 'auto-translate'
      ? 'Translates to English'
      : selectedLanguages(preference).map((code) => languageNames.of(code) ?? code).join(', ') || 'Auto-detect',
  };
}

interface ColumnProps {
  label: string;
  /** Tooltip with the whole value */
  title?: string;
  onClick?: () => void;
  children: React.ReactNode;
}

function Column({ label, title, onClick, children }: ColumnProps) {
  const content = (
    <>
      <span className="block text-xs font-medium text-ink-muted">{label}</span>
      <span className="mt-1.5 flex items-center gap-2">{children}</span>
    </>
  );
  const box = 'min-w-0 rounded-sm px-4 py-3 text-left first:rounded-tl-[17px]';
  if (!onClick) return <div className={box}>{content}</div>;
  return (
    <button
      type="button" title={title} onClick={onClick}
      className={`${box} hover:bg-hover focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring`}
    >
      {content}
    </button>
  );
}

interface HomeSummaryProps {
  cards: MeetingCard[] | null;
  hasMicrophone: boolean;
  onLanguage: () => void;
}

/** What a recording will use, and how much was recorded lately. */
export function HomeSummary({ cards, hasMicrophone, onLanguage }: HomeSummaryProps) {
  const { selectedDevices, transcriptModelConfig } = useConfig();
  const { openSettings } = useSettings();
  const { engine, language } = useTranscription();
  const microphone = selectedDevices.micDevice ? cachedDeviceLabel(selectedDevices.micDevice) : 'Default microphone';
  const hasLanguages = transcriptModelConfig.provider === 'localWhisper' || transcriptModelConfig.provider === 'tinyasr';
  const week = thisWeek(cards ?? []);

  return (
    <div className="grid grid-cols-3 overflow-hidden rounded-b-sm rounded-t-card border border-line bg-card">
      <Column label="Microphone" title={microphone} onClick={() => openSettings('recording')}>
        <Mic aria-hidden="true" className="size-3.5 shrink-0" />
        {hasMicrophone
          ? <span className="truncate">{microphone}</span>
          : <span className="truncate text-warn-ink">Not found</span>}
      </Column>
      <Column
        label="Transcription" title={`${engine} (${transcriptModelConfig.model}), ${language}`}
        onClick={() => (hasLanguages ? onLanguage() : openSettings('transcription'))}
      >
        <AudioLines aria-hidden="true" className="size-3.5 shrink-0" />
        <span className="truncate">{engine} <span className="text-ink-muted">{language}</span></span>
      </Column>
      <Column label="This week">
        {cards === null ? <span className="text-ink-muted">—</span> : (
          <span className="truncate">
            {week.count} <span className="text-ink-muted">{week.count === 1 ? 'meeting' : 'meetings'}</span>
            {week.count > 0 && <span className="ml-3">{meetingLength(week.seconds)}</span>}
          </span>
        )}
      </Column>
    </div>
  );
}
