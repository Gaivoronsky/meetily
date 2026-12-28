import React from 'react';
import { Check } from 'lucide-react';
import { type LanguageOption, selectedLanguages, toggleLanguage } from '@/lib/tinyasr';

interface TinyAsrLanguagePickerProps {
  /** "auto", one code, or several like "ru,en" */
  value: string;
  onChange: (value: string) => void;
  /** Automatic detection and the languages of the model */
  options: LanguageOption[];
  disabled?: boolean;
}

/** Lets the user pick any number of the languages that a TinyASR model supports. */
export function TinyAsrLanguagePicker({
  value,
  onChange,
  options,
  disabled = false,
}: TinyAsrLanguagePickerProps) {
  const selected = selectedLanguages(value);

  return (
    <fieldset disabled={disabled} className="disabled:opacity-40">
      <legend className="sr-only">Transcription languages</legend>
      <div className="flex flex-wrap gap-1.5">
        {options.map(({ code, name }) => {
          const isAuto = code === 'auto';
          const isChecked = isAuto ? selected.length === 0 : selected.includes(code);
          return (
            <label key={code} className="relative">
              <input
                type="checkbox"
                className="peer sr-only"
                checked={isChecked}
                onChange={() => onChange(isAuto ? 'auto' : toggleLanguage(value, code))}
              />
              <span
                className={`flex h-7 items-center gap-1 rounded-md border px-2.5 text-ctl peer-focus-visible:ring-2 peer-focus-visible:ring-ring ${
                  isChecked ? 'border-brand-bright bg-brand-soft text-ink' : 'border-line bg-control text-ink-muted hover:text-ink'
                }`}
              >
                {isChecked && <Check aria-hidden="true" className="size-3 text-brand-ink" />}
                {name}
              </span>
            </label>
          );
        })}
      </div>
      <p className="mt-2 text-xs text-ink-muted">
        Select every language spoken in the meeting. Only these will be recognized.
      </p>
    </fieldset>
  );
}
