import React from 'react';
import { CLAUDE_CODE_MODELS, claudeModelName } from '@/components/ClaudeCodeStatus';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';

interface ClaudeModelSelectProps {
  label: string;
  value: string;
  onChange: (model: string) => void;
}

export function ClaudeModelSelect({ label, value, onChange }: ClaudeModelSelectProps) {
  return (
    <Select value={value} onValueChange={onChange}>
      <SelectTrigger className="w-44" aria-label={label}>
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {CLAUDE_CODE_MODELS.map((model) => (
          <SelectItem key={model} value={model}>{claudeModelName(model)}</SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}
