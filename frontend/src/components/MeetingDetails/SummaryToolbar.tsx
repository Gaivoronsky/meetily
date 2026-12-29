"use client";

import { useEffect, useState } from 'react';
import { Check, Copy, FileText, Loader2, NotebookPen, Sparkles, Square } from 'lucide-react';
import { ModelConfig, ModelSettingsModal } from '@/components/ModelSettingsModal';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import Analytics from '@/lib/analytics';
import { cn } from '@/lib/utils';
import { SummaryContextField } from './SummaryContextField';
import { SummaryLanguageMenu } from './SummaryLanguageMenu';
import { SummaryModelMenu } from './SummaryModelMenu';
import { SummaryVersionsMenu } from './SummaryVersionsMenu';
import { ToolbarLabel } from './ToolbarLabel';

interface SummaryToolbarProps {
  meetingId: string;
  /** There is a transcript, or at least notes */
  canSummarize: boolean;
  hasSummary: boolean;
  isGenerating: boolean;
  /** Claude writes the summary, by default or for this meeting */
  isClaude: boolean;
  onGenerate: () => void;
  onStop: () => void;

  context: string;
  onContextChange: (context: string) => void;
  templates: Array<{ id: string; name: string; description: string }>;
  selectedTemplate: string;
  onTemplateSelect: (templateId: string, templateName: string) => void;

  modelConfig: ModelConfig;
  setModelConfig: (config: ModelConfig | ((prev: ModelConfig) => ModelConfig)) => void;
  onSaveModelConfig: (config?: ModelConfig) => Promise<void>;
  isModelConfigLoading: boolean;
  claudeModel: string | null;
  onClaudeModelChange: (model: string | null) => void;
  /** Receives a function that opens the model settings */
  onOpenModelSettings: (openFn: () => void) => void;

  isDirty: boolean;
  isSaving: boolean;
  onSave: () => Promise<void>;
  onCopy: () => Promise<void>;
  /** Counts the summaries that were shown */
  summaryVersion: number;
  onRestore: (summary: unknown) => void;
}

/** Everything about the summary, in the same row as the tabs. */
export function SummaryToolbar({
  meetingId,
  canSummarize,
  hasSummary,
  isGenerating,
  isClaude,
  onGenerate,
  onStop,
  context,
  onContextChange,
  templates,
  selectedTemplate,
  onTemplateSelect,
  modelConfig,
  setModelConfig,
  onSaveModelConfig,
  isModelConfigLoading,
  claudeModel,
  onClaudeModelChange,
  onOpenModelSettings,
  isDirty,
  isSaving,
  onSave,
  onCopy,
  summaryVersion,
  onRestore,
}: SummaryToolbarProps) {
  const [settingsDialogOpen, setSettingsDialogOpen] = useState(false);

  useEffect(() => {
    onOpenModelSettings(() => setSettingsDialogOpen(true));
  }, [onOpenModelSettings]);

  const canEdit = hasSummary && !isGenerating;
  const templateName = templates.find(({ id }) => id === selectedTemplate)?.name ?? 'Template';
  return (
    <div data-roomy={!hasSummary && !isGenerating} className="group/toolbar flex min-w-0 items-center gap-1">
      {canEdit && isDirty && (
        <>
          <span className="hidden whitespace-nowrap px-1 text-xs text-warn-ink @[50rem]:inline">Unsaved changes</span>
          <Button
            title={isSaving ? 'Saving...' : 'Save changes'}
            disabled={isSaving}
            onClick={() => {
              Analytics.trackButtonClick('save_changes', 'meeting_details');
              void onSave();
            }}
          >
            {isSaving && <Loader2 className="animate-spin" />} Save
          </Button>
        </>
      )}
      {canEdit && (
        <Button
          variant="ghost"
          size="icon"
          title="Copy summary"
          aria-label="Copy summary"
          onClick={() => {
            Analytics.trackButtonClick('copy_summary', 'meeting_details');
            void onCopy();
          }}
        >
          <Copy />
        </Button>
      )}
      {canEdit && <SummaryVersionsMenu meetingId={meetingId} revision={summaryVersion} isDirty={isDirty} onRestore={onRestore} />}

      {canSummarize && (
        <>
          {/* Without a summary the field is on the page */}
          {hasSummary && (
            <Popover>
              <PopoverTrigger asChild>
                <Button
                  variant="ghost"
                  size="icon"
                  title="Context for the summary"
                  aria-label={context.trim() ? 'Context for the summary: added' : 'Context for the summary'}
                  className={cn(context.trim() && 'text-brand-ink')}
                >
                  <NotebookPen />
                </Button>
              </PopoverTrigger>
              <PopoverContent className="w-80 space-y-2">
                <p className="text-sm font-medium">Context for the next summary</p>
                <SummaryContextField value={context} onChange={onContextChange} />
              </PopoverContent>
            </Popover>
          )}

          {templates.length > 0 && (
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button variant="ghost" className="min-w-0 px-2" title={`Summary template: ${templateName}`} aria-label="Summary template">
                  <FileText />
                  <ToolbarLabel>{templateName}</ToolbarLabel>
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end">
                <DropdownMenuLabel>Template</DropdownMenuLabel>
                {templates.map((template) => (
                  <DropdownMenuItem
                    key={template.id}
                    role="menuitemradio"
                    aria-checked={selectedTemplate === template.id}
                    onClick={() => onTemplateSelect(template.id, template.name)}
                    title={template.description}
                    className="justify-between gap-4"
                  >
                    <span>{template.name}</span>
                    {selectedTemplate === template.id && <Check className="text-brand-ink" />}
                  </DropdownMenuItem>
                ))}
              </DropdownMenuContent>
            </DropdownMenu>
          )}

          <SummaryLanguageMenu meetingId={meetingId} />

          <SummaryModelMenu
            defaultConfig={modelConfig}
            claudeModel={claudeModel}
            onClaudeModelChange={onClaudeModelChange}
            onOpenSettings={() => setSettingsDialogOpen(true)}
          />
          <Dialog open={settingsDialogOpen} onOpenChange={setSettingsDialogOpen}>
            <DialogContent aria-describedby={undefined}>
              <DialogTitle>Summary model</DialogTitle>
              <ModelSettingsModal
                onSave={async (config) => {
                  await onSaveModelConfig(config);
                  setSettingsDialogOpen(false);
                }}
                modelConfig={modelConfig}
                setModelConfig={setModelConfig}
                skipInitialFetch={true}
                layout="dialog"
              />
            </DialogContent>
          </Dialog>

          {isGenerating ? (
            <Button
              variant="secondary"
              className="ml-1"
              title="Stop summary generation"
              onClick={() => {
                Analytics.trackButtonClick('stop_summary_generation', 'meeting_details');
                onStop();
              }}
            >
              <Square fill="currentColor" className="!size-2.5" /> Stop
            </Button>
          ) : hasSummary && (
            <Button
              // Saving comes first
              variant={isDirty ? 'secondary' : isClaude ? 'clay' : 'default'}
              className="ml-1"
              title={isModelConfigLoading ? 'Loading the model settings...' : 'Write the summary again'}
              aria-label="Regenerate the summary"
              disabled={isModelConfigLoading}
              onClick={onGenerate}
            >
              {isModelConfigLoading ? <Loader2 className="animate-spin" /> : <Sparkles />}
              <span className="hidden @[33rem]:inline">Regenerate</span>
            </Button>
          )}
        </>
      )}
    </div>
  );
}
