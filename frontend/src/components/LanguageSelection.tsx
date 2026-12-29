import React, { useState, useEffect } from 'react';
import Analytics from '@/lib/analytics';
import { toast } from 'sonner';
import { useConfig } from '@/contexts/ConfigContext';
import { LANGUAGES } from '@/lib/languages';
import { isEnglishOnly } from '@/lib/parakeet';
import {
  TinyAsrAPI,
  languageForModel,
  languageOptionsForModel,
  languagePreferenceName,
  selectedLanguages,
  tinyAsrLanguageOptions,
} from '@/lib/tinyasr';
import { SearchSelect } from './SearchSelect';
import { TinyAsrLanguagePicker } from './TinyAsrLanguagePicker';
import { SettingsBlock, SettingsRow } from './ui/settings-group';

interface LanguageSelectionProps {
  selectedLanguage: string;
  onLanguageChange?: (language: string) => void;
  disabled?: boolean;
  provider?: 'localWhisper' | 'parakeet' | 'tinyasr' | 'cohere' | 'deepgram' | 'elevenLabs' | 'groq' | 'openai';
  model?: string;
}

/** A row of settings: the language of the transcription, as far as the model lets the user choose it. */
export function LanguageSelection({
  selectedLanguage,
  onLanguageChange,
  disabled = false,
  provider = 'localWhisper',
  model
}: LanguageSelectionProps) {
  const [saving, setSaving] = useState(false);
  const { setSelectedLanguage } = useConfig();
  const [tinyAsrLanguages, setTinyAsrLanguages] = useState<string[]>([]);

  // Each TinyASR model supports only its own languages
  const isTinyAsr = provider === 'tinyasr';
  useEffect(() => {
    if (!isTinyAsr) return;
    let isCurrent = true;
    TinyAsrAPI.getAvailableModels()
      .then((models) => {
        if (isCurrent) setTinyAsrLanguages(models.find(({ name }) => name === model)?.languages ?? []);
      })
      .catch((error) => console.error('Failed to load TinyASR languages:', error));
    return () => { isCurrent = false; };
  }, [isTinyAsr, model]);

  // Parakeet only supports auto-detection (doesn't support manual language selection)
  const isParakeet = provider === 'parakeet';
  const availableLanguages = isTinyAsr ? tinyAsrLanguageOptions(tinyAsrLanguages) : languageOptionsForModel({ provider }, LANGUAGES);
  // TinyASR cannot translate, and other engines cannot take several languages: both detect instead
  const shownLanguage = isTinyAsr
    ? (selectedLanguages(selectedLanguage).filter((code) => tinyAsrLanguages.includes(code)).join(',') || 'auto')
    : languageForModel(selectedLanguage, isParakeet ? undefined : { provider });

  const handleLanguageChange = async (languageCode: string) => {
    setSaving(true);
    try {
      // Save language preference to localStorage and sync to backend
      setSelectedLanguage(languageCode);
      onLanguageChange?.(languageCode);

      // Track language selection analytics
      const languageName = isTinyAsr
        ? languagePreferenceName(languageCode, availableLanguages)
        : availableLanguages.find(lang => lang.code === languageCode)?.name;
      await Analytics.track('language_selected', {
        language_code: languageCode,
        language_name: languageName || 'Unknown',
        is_auto_detect: (languageCode === 'auto').toString(),
        is_auto_translate: (languageCode === 'auto-translate').toString()
      });

    } catch (error) {
      console.error('Failed to save language preference:', error);
      toast.error("Failed to save language preference", {
        description: error instanceof Error ? error.message : String(error)
      });
    } finally {
      setSaving(false);
    }
  };

  if (isTinyAsr) {
    return (
      <SettingsBlock className="space-y-2">
        <div>Languages</div>
        <TinyAsrLanguagePicker
          value={shownLanguage}
          onChange={handleLanguageChange}
          options={availableLanguages}
          disabled={disabled || saving}
        />
      </SettingsBlock>
    );
  }

  if (isParakeet) {
    return (
      <SettingsRow
        label="Language"
        description={isEnglishOnly(model ?? '')
          ? 'This model knows no other language. Version 3 of Parakeet knows 25.'
          : 'Parakeet detects the language by itself. Use Whisper if you need to set it.'}
      >
        <span className="text-ink-muted">{isEnglishOnly(model ?? '') ? 'English' : 'Automatic'}</span>
      </SettingsRow>
    );
  }

  return (
    <SettingsRow
      label="Language"
      description={
        provider === 'cohere' ? `This model knows only the 14 languages of the list, not Russian.${shownLanguage === 'auto' ? ' With a chosen language it understands short remarks better.' : ''}`
          : shownLanguage === 'auto' ? 'Detection can be wrong: choosing a language is safer.'
          : shownLanguage === 'auto-translate' ? 'Everything is translated to English.'
            : 'Transcription is optimized for this language.'
      }
    >
      <SearchSelect
        label="Transcription language"
        className="w-56"
        value={shownLanguage}
        options={availableLanguages.map(({ code, name }) => ({
          value: code,
          label: name,
          hint: code.startsWith('auto') ? undefined : code,
        }))}
        onChange={handleLanguageChange}
        placeholder="Select language"
        searchPlaceholder="Find a language"
        empty="No language found"
        disabled={disabled || saving}
      />
    </SettingsRow>
  );
}
