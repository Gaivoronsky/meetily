import React, { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Copy, Ellipsis, Plus, RotateCcw, Trash2 } from 'lucide-react';
import { toast } from 'sonner';
import { ConfirmationModal } from '@/components/ConfirmationModel/confirmation-modal';
import { SummaryTemplateEditor } from '@/components/SummaryTemplateEditor';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { useRecordingWindow } from '@/contexts/RecordingWindowContext';
import { tellTemplatesChanged, useTemplateList } from '@/hooks/useTemplateList';
import type { SummaryTemplate, TemplateInfo } from '@/lib/summaryTemplates';

const EMPTY: SummaryTemplate = { name: '', description: '', instruction: '', sections: [] };

/** The templates of summaries. A built-in one that is changed gets a file of the user, and comes back without it. */
export function SummaryTemplates() {
  const templates = useTemplateList();
  const { settings, change } = useRecordingWindow();
  /** Without an ID it becomes a new one */
  const [edited, setEdited] = useState<{ id: string | null; template: SummaryTemplate } | null>(null);
  const [deleted, setDeleted] = useState<TemplateInfo | null>(null);

  const open = async ({ id }: TemplateInfo, isCopy: boolean) => {
    try {
      const template = await invoke<SummaryTemplate>('get_summary_template', { id });
      setEdited(isCopy ? { id: null, template: { ...template, name: `${template.name} copy` } } : { id, template });
    } catch (error) {
      toast.error('Could not open the template', { description: String(error) });
    }
  };

  const remove = async ({ id, is_built_in }: TemplateInfo) => {
    setDeleted(null);
    try {
      await invoke('delete_summary_template', { id });
      if (!is_built_in && settings?.template === id) void change({ template: 'standard_meeting' });
    } catch (error) {
      toast.error('Could not delete the template', { description: String(error) });
    }
    tellTemplatesChanged();
  };

  if (!templates?.length) return null;
  return (
    <SettingsGroup
      title="Templates" description="What a summary looks like. The recording window and each meeting offer all of them."
      action={<Button variant="outline" onClick={() => setEdited({ id: null, template: EMPTY })}><Plus /> New template</Button>}
    >
      {templates.map((template) => (
        <SettingsRow key={template.id} label={template.name} description={template.description}>
          {template.is_own && <span className="text-xs text-ink-muted">{template.is_built_in ? 'Changed' : 'Own'}</span>}
          <Button variant="outline" aria-label={`Edit ${template.name}`} onClick={() => void open(template, false)}>Edit</Button>
          {/* Not modal: a modal menu keeps the page blocked while it opens the dialog */}
          <DropdownMenu modal={false}>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost" size="icon" title="More" aria-label={`More for ${template.name}`}><Ellipsis /></Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              <DropdownMenuItem onClick={() => void open(template, true)}><Copy /> Duplicate</DropdownMenuItem>
              {template.is_own && (
                <DropdownMenuItem onClick={() => setDeleted(template)}>
                  {template.is_built_in ? <><RotateCcw /> Restore the original</> : <><Trash2 /> Delete</>}
                </DropdownMenuItem>
              )}
            </DropdownMenuContent>
          </DropdownMenu>
        </SettingsRow>
      ))}
      {edited && <SummaryTemplateEditor id={edited.id} template={edited.template} onClose={() => setEdited(null)} />}
      <ConfirmationModal
        isOpen={deleted !== null}
        title={deleted?.is_built_in ? 'Restore the original' : 'Delete the template'}
        action={deleted?.is_built_in ? 'Restore' : 'Delete'}
        text={deleted?.is_built_in
          ? `Your changes to “${deleted.name}” are deleted.`
          : `“${deleted?.name}” is deleted. Summaries that were written with it stay.`}
        onCancel={() => setDeleted(null)}
        onConfirm={() => { if (deleted) void remove(deleted); }}
      />
    </SettingsGroup>
  );
}
