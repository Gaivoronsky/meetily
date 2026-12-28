import React, { useState, useEffect } from 'react';
import Analytics from '@/lib/analytics';
import { toast } from 'sonner';
import { useConfig } from '@/contexts/ConfigContext';
import {
  TinyAsrAPI,
  languageForModel,
  languagePreferenceName,
  selectedLanguages,
  tinyAsrLanguageOptions,
} from '@/lib/tinyasr';
import { SearchSelect } from './SearchSelect';
import { TinyAsrLanguagePicker } from './TinyAsrLanguagePicker';
import { SettingsBlock, SettingsRow } from './ui/settings-group';

export interface Language {
  code: string;
  name: string;
}

// ISO 639-1 language codes supported by Whisper
const LANGUAGES: Language[] = [
  { code: 'auto', name: 'Auto-detect' },
  { code: 'auto-translate', name: 'Auto-detect, translate to English' },
  { code: 'en', name: 'English' },
  { code: 'zh', name: 'Chinese' },
  { code: 'de', name: 'German' },
  { code: 'es', name: 'Spanish' },
  { code: 'ru', name: 'Russian' },
  { code: 'ko', name: 'Korean' },
  { code: 'fr', name: 'French' },
  { code: 'ja', name: 'Japanese' },
  { code: 'pt', name: 'Portuguese' },
  { code: 'tr', name: 'Turkish' },
  { code: 'pl', name: 'Polish' },
  { code: 'ca', name: 'Catalan' },
  { code: 'nl', name: 'Dutch' },
  { code: 'ar', name: 'Arabic' },
  { code: 'sv', name: 'Swedish' },
  { code: 'it', name: 'Italian' },
  { code: 'id', name: 'Indonesian' },
  { code: 'hi', name: 'Hindi' },
  { code: 'fi', name: 'Finnish' },
  { code: 'vi', name: 'Vietnamese' },
  { code: 'he', name: 'Hebrew' },
  { code: 'uk', name: 'Ukrainian' },
  { code: 'el', name: 'Greek' },
  { code: 'ms', name: 'Malay' },
  { code: 'cs', name: 'Czech' },
  { code: 'ro', name: 'Romanian' },
  { code: 'da', name: 'Danish' },
  { code: 'hu', name: 'Hungarian' },
  { code: 'ta', name: 'Tamil' },
  { code: 'no', name: 'Norwegian' },
  { code: 'th', name: 'Thai' },
  { code: 'ur', name: 'Urdu' },
  { code: 'hr', name: 'Croatian' },
  { code: 'bg', name: 'Bulgarian' },
  { code: 'lt', name: 'Lithuanian' },
  { code: 'la', name: 'Latin' },
  { code: 'mi', name: 'Maori' },
  { code: 'ml', name: 'Malayalam' },
  { code: 'cy', name: 'Welsh' },
  { code: 'sk', name: 'Slovak' },
  { code: 'te', name: 'Telugu' },
  { code: 'fa', name: 'Persian' },
  { code: 'lv', name: 'Latvian' },
  { code: 'bn', name: 'Bengali' },
  { code: 'sr', name: 'Serbian' },
  { code: 'az', name: 'Azerbaijani' },
  { code: 'sl', name: 'Slovenian' },
  { code: 'kn', name: 'Kannada' },
  { code: 'et', name: 'Estonian' },
  { code: 'mk', name: 'Macedonian' },
  { code: 'br', name: 'Breton' },
  { code: 'eu', name: 'Basque' },
  { code: 'is', name: 'Icelandic' },
  { code: 'hy', name: 'Armenian' },
  { code: 'ne', name: 'Nepali' },
  { code: 'mn', name: 'Mongolian' },
  { code: 'bs', name: 'Bosnian' },
  { code: 'kk', name: 'Kazakh' },
  { code: 'sq', name: 'Albanian' },
  { code: 'sw', name: 'Swahili' },
  { code: 'gl', name: 'Galician' },
  { code: 'mr', name: 'Marathi' },
  { code: 'pa', name: 'Punjabi' },
  { code: 'si', name: 'Sinhala' },
  { code: 'km', name: 'Khmer' },
  { code: 'sn', name: 'Shona' },
  { code: 'yo', name: 'Yoruba' },
  { code: 'so', name: 'Somali' },
  { code: 'af', name: 'Afrikaans' },
  { code: 'oc', name: 'Occitan' },
  { code: 'ka', name: 'Georgian' },
  { code: 'be', name: 'Belarusian' },
  { code: 'tg', name: 'Tajik' },
  { code: 'sd', name: 'Sindhi' },
  { code: 'gu', name: 'Gujarati' },
  { code: 'am', name: 'Amharic' },
  { code: 'yi', name: 'Yiddish' },
  { code: 'lo', name: 'Lao' },
  { code: 'uz', name: 'Uzbek' },
  { code: 'fo', name: 'Faroese' },
  { code: 'ht', name: 'Haitian Creole' },
  { code: 'ps', name: 'Pashto' },
  { code: 'tk', name: 'Turkmen' },
  { code: 'nn', name: 'Norwegian Nynorsk' },
  { code: 'mt', name: 'Maltese' },
  { code: 'sa', name: 'Sanskrit' },
  { code: 'lb', name: 'Luxembourgish' },
  { code: 'my', name: 'Myanmar' },
  { code: 'bo', name: 'Tibetan' },
  { code: 'tl', name: 'Tagalog' },
  { code: 'mg', name: 'Malagasy' },
  { code: 'as', name: 'Assamese' },
  { code: 'tt', name: 'Tatar' },
  { code: 'haw', name: 'Hawaiian' },
  { code: 'ln', name: 'Lingala' },
  { code: 'ha', name: 'Hausa' },
  { code: 'ba', name: 'Bashkir' },
  { code: 'jw', name: 'Javanese' },
  { code: 'su', name: 'Sundanese' },
];

interface LanguageSelectionProps {
  selectedLanguage: string;
  onLanguageChange?: (language: string) => void;
  disabled?: boolean;
  provider?: 'localWhisper' | 'parakeet' | 'tinyasr' | 'deepgram' | 'elevenLabs' | 'groq' | 'openai';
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
  const availableLanguages = isTinyAsr ? tinyAsrLanguageOptions(tinyAsrLanguages) : LANGUAGES;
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
        description="Parakeet detects the language by itself. Use Whisper if you need to set it."
      >
        <span className="text-ink-muted">Automatic</span>
      </SettingsRow>
    );
  }

  return (
    <SettingsRow
      label="Language"
      description={
        shownLanguage === 'auto' ? 'Detection can be wrong: choosing a language is safer.'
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
