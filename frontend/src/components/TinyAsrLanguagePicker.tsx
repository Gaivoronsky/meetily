import React from 'react';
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
    <fieldset disabled={disabled} className="space-y-1">
      <legend className="sr-only">Transcription languages</legend>
      <div className="grid grid-cols-2 gap-1">
      {options.map(({ code, name }) => {
        const isAuto = code === 'auto';
        return (
          <label
            key={code}
            className={`${isAuto ? 'col-span-2 ' : ''}flex items-center gap-2 px-3 py-2 text-sm rounded-md border border-gray-200 ${
              disabled ? 'opacity-50 cursor-not-allowed' : 'cursor-pointer hover:bg-gray-50'
            }`}
          >
            <input
              type="checkbox"
              className="h-4 w-4 accent-blue-600"
              checked={isAuto ? selected.length === 0 : selected.includes(code)}
              onChange={() => onChange(isAuto ? 'auto' : toggleLanguage(value, code))}
            />
            {name}
          </label>
        );
      })}
      </div>
      <p className="text-xs text-gray-500 pt-1">
        Select every language spoken in the meeting. Only these will be recognized.
      </p>
    </fieldset>
  );
}
