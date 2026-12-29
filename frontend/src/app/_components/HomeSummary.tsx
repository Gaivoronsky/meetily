import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { AudioLines, Mic } from 'lucide-react';
import { Statistics } from '@/components/Dictation/Statistics';
import { useConfig } from '@/contexts/ConfigContext';
import { useDictation } from '@/contexts/DictationContext';
import { useSettings } from '@/contexts/SettingsContext';
import type { MeetingCard } from '@/hooks/useMeetingCards';
import { usePreferredMicrophone } from '@/hooks/usePreferredMicrophone';
import { cachedDeviceLabel } from '@/lib/audioDevices';
import { dictationKeys } from '@/lib/dictation';
import { shortcutKeycaps } from '@/lib/shortcut';
import { meetingLength, thisWeek } from '@/lib/time';
import { languageForModel, selectedLanguages, TinyAsrAPI } from '@/lib/tinyasr';
import { cn } from '@/lib/utils';

const languageNames = new Intl.DisplayNames(['en'], { type: 'language' });

const ENGINES: Record<string, string> = { localWhisper: 'Whisper', parakeet: 'Parakeet', tinyasr: 'TinyASR', cohere: 'Cohere' };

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

interface DictationStats { words: number; duration_ms: number }

/** Words per minute */
const speed = ({ words, duration_ms }: DictationStats) => Math.round(words / Math.max(duration_ms / 60_000, 1 / 60));

/** Words of all dictations, and how fast they were spoken. Null before the first one. */
function useDictationStats(): DictationStats | null {
  const [stats, setStats] = useState<DictationStats | null>(null);
  useEffect(() => {
    const load = () => invoke<DictationStats>('get_dictation_stats')
      .then((next) => setStats(next.words > 0 ? next : null))
      .catch((error) => console.error('Failed to load the statistics of dictation:', error));
    void load();
    const listening = listen('dictations-changed', load);
    return () => { void listening.then((stop) => stop()); };
  }, []);
  return stats;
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
  const preferred = usePreferredMicrophone();
  const microphone = selectedDevices.micDevice ? cachedDeviceLabel(selectedDevices.micDevice) : preferred ?? 'Default microphone';
  const hasLanguages = ['localWhisper', 'tinyasr', 'cohere'].includes(transcriptModelConfig.provider);
  const week = thisWeek(cards ?? []);
  const { overview } = useDictation();
  const stats = useDictationStats();
  const [hasStatistics, setHasStatistics] = useState(false);
  const keys = overview?.supported ? dictationKeys(overview) : null;

  return (
    // The keys are always shown whole. The other columns give way, and have their whole text in the title.
    <div className={cn('grid auto-cols-fr grid-flow-col overflow-hidden rounded-b-sm rounded-t-card border border-line bg-card', overview?.supported && 'grid-cols-[minmax(max-content,1fr)]')}>
      {overview?.supported && (
        <Column label="Dictate" title="Shortcuts of dictation" onClick={() => openSettings('shortcuts')}>
          {keys ? (
            <>
              {keys.isHeld ? 'Hold' : 'Press'}
              <span className="flex shrink-0 gap-0.5">
                {shortcutKeycaps(keys.shortcut).map((key) => (
                  <kbd key={key} className="whitespace-nowrap rounded-sm bg-keycap px-1.5 py-px font-sans text-ctl font-medium shadow-keycap">{key}</kbd>
                ))}
              </span>
            </>
          ) : <span className="text-ink-muted">Choose a shortcut</span>}
        </Column>
      )}
      <Column label="Microphone" title={microphone} onClick={() => openSettings('sound')}>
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
      <Column label={stats ? 'Dictated' : 'This week'} title={stats ? `${stats.words.toLocaleString('en-US')} words, ${speed(stats)} words per minute` : undefined} onClick={stats ? () => setHasStatistics(true) : undefined}>
        {stats ? (
          <span className="truncate">
            {stats.words.toLocaleString('en-US')} <span className="text-ink-muted">words</span>
            <span className="ml-3 hidden lg:inline">{speed(stats)} <span className="text-ink-muted">WPM</span></span>
          </span>
        ) : cards === null ? <span className="text-ink-muted">—</span> : (
          <span className="truncate">
            {week.count} <span className="text-ink-muted">{week.count === 1 ? 'meeting' : 'meetings'}</span>
            {week.count > 0 && <span className="ml-3">{meetingLength(week.seconds)}</span>}
          </span>
        )}
      </Column>
      <Statistics isOpen={hasStatistics} onClose={() => setHasStatistics(false)} />
    </div>
  );
}
