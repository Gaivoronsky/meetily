import React from 'react';
import { Check, Cpu } from 'lucide-react';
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
import { cn } from '@/lib/utils';
import { ToolbarLabel } from './ToolbarLabel';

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
  const defaultName = isClaudeDefault ? claudeModelName(defaultConfig.model) : defaultConfig.model;
  const currentName = claudeModel ? claudeModelName(claudeModel) : defaultName;
  const choices = [
    { model: null, label: `${defaultName} (default)` },
    ...CLAUDE_CODE_MODELS
      .filter((model) => !isClaudeDefault || model !== defaultConfig.model)
      .map((model) => ({ model, label: claudeModelName(model) })),
  ];

  return (
    // Not modal: a modal menu keeps the page blocked while it opens the settings dialog
    <DropdownMenu modal={false}>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" className="min-w-0 px-2" title={`Model for this summary: ${currentName}`}>
          {/* The color says that this is not the default, also without the name */}
          <Cpu className={cn(claudeModel && 'text-brand-ink')} />
          <ToolbarLabel>{currentName}</ToolbarLabel>
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuLabel>Model for this summary</DropdownMenuLabel>
        {choices.map(({ model, label }) => (
          <DropdownMenuItem
            key={label}
            role="menuitemradio"
            aria-checked={claudeModel === model}
            onClick={() => onClaudeModelChange(model)}
            className="justify-between gap-4"
          >
            <span>{label}</span>
            {claudeModel === model && <Check className="text-brand-ink" />}
          </DropdownMenuItem>
        ))}
        <DropdownMenuSeparator />
        <DropdownMenuItem onClick={onOpenSettings}>Change the default...</DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
