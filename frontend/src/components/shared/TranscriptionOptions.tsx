import React, { useMemo } from 'react';
import { Loader2 } from 'lucide-react';
import { TinyAsrLanguagePicker } from '@/components/TinyAsrLanguagePicker';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { SettingsBlock, SettingsRow } from '@/components/ui/settings-group';
import { LANGUAGES } from '@/constants/languages';
import type { ModelOption } from '@/hooks/useTranscriptionModels';
import { languageOptionsForModel } from '@/lib/tinyasr';

// Rows for the dialogs that transcribe a file: import and retranscription

interface LanguageRowProps {
  model: ModelOption | undefined;
  value: string;
  onChange: (value: string) => void;
}

export function LanguageRow({ model, value, onChange }: LanguageRowProps) {
  const options = useMemo(() => languageOptionsForModel(model, LANGUAGES), [model]);

  if (model?.provider === 'parakeet') {
    return <SettingsRow label="Language" description="Parakeet always detects the language itself." />;
  }
  if (model?.provider === 'tinyasr') {
    return (
      <SettingsBlock className="space-y-2">
        <div className="text-sm">Language</div>
        <TinyAsrLanguagePicker value={value} onChange={onChange} options={options} />
      </SettingsBlock>
    );
  }
  return (
    <SettingsRow label="Language" description="Automatic detection is less accurate.">
      <Select value={value} onValueChange={onChange}>
        <SelectTrigger className="w-80" aria-label="Language">
          <SelectValue placeholder="Select language" />
        </SelectTrigger>
        <SelectContent className="max-h-60">
          {options.map(({ code, name }) => <SelectItem key={code} value={code}>{name}</SelectItem>)}
        </SelectContent>
      </Select>
    </SettingsRow>
  );
}

interface ModelRowProps {
  models: ModelOption[];
  /** "provider:name" */
  value: string;
  onChange: (value: string) => void;
  isLoading: boolean;
}

export function ModelRow({ models, value, onChange, isLoading }: ModelRowProps) {
  if (models.length === 0) {
    return isLoading ? (
      <SettingsRow label="Model">
        <span className="flex items-center gap-2 text-sm text-ink-muted">
          <Loader2 className="size-3.5 animate-spin" /> Loading models...
        </span>
      </SettingsRow>
    ) : null;
  }
  return (
    <SettingsRow label="Model">
      <Select value={value} onValueChange={onChange} disabled={isLoading}>
        <SelectTrigger className="w-80" aria-label="Model">
          <SelectValue placeholder="Select model" />
        </SelectTrigger>
        <SelectContent>
          {models.map(({ provider, name, displayName, size_mb }) => (
            <SelectItem key={`${provider}:${name}`} value={`${provider}:${name}`}>
              {/* The name may start with an emoji */}
              {displayName.replace(/^\P{L}+/u, '')} ({Math.round(size_mb)} MB)
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </SettingsRow>
  );
}
