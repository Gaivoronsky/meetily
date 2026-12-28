import React from 'react';
import { Check, Settings } from 'lucide-react';
import { CLAUDE_CODE_MODELS, claudeModelName } from '@/components/ClaudeCodeStatus';
import type { ModelConfig } from '@/components/ModelSettingsModal';
import { Button } from '@/components/ui/button';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';

interface SummaryModelMenuProps {
  defaultConfig: ModelConfig;
  /** Claude model chosen for this meeting only, or null for the default */
  claudeModel: string | null;
  onClaudeModelChange: (model: string | null) => void;
  onOpenSettings: () => void;
}

/** Chooses the model for the next summaries of the open meeting without changing the default. */
export function SummaryModelMenu({ defaultConfig, claudeModel, onClaudeModelChange, onOpenSettings }: SummaryModelMenuProps) {
  const isClaudeDefault = defaultConfig.provider === 'claude-code';
  const choices = [
    { model: null, label: `${isClaudeDefault ? claudeModelName(defaultConfig.model) : defaultConfig.model} (default)` },
    ...CLAUDE_CODE_MODELS
      .filter((model) => !isClaudeDefault || model !== defaultConfig.model)
      .map((model) => ({ model, label: claudeModelName(model) })),
  ];

  return (
    // Not modal: a modal menu keeps the page blocked while it opens the settings dialog
    <DropdownMenu modal={false}>
      <DropdownMenuTrigger asChild>
        <Button variant="outline" size="sm" title="Model for this summary">
          <Settings />
          {claudeModel
            ? <span>{claudeModelName(claudeModel)}</span>
            : <span className="hidden @[40rem]:inline">AI Model</span>}
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuLabel>Model for this summary</DropdownMenuLabel>
        {choices.map(({ model, label }) => (
          <DropdownMenuItem
            key={label}
            onClick={() => onClaudeModelChange(model)}
            className="flex items-center justify-between gap-2"
          >
            <span>{label}</span>
            {claudeModel === model && <Check className="h-4 w-4 text-green-600" />}
          </DropdownMenuItem>
        ))}
        <DropdownMenuSeparator />
        <DropdownMenuItem onClick={onOpenSettings}>Change the default...</DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
