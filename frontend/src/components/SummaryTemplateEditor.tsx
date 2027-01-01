import React, { useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Loader2, MoveDown, MoveUp, Plus, Trash2 } from 'lucide-react';
import { toast } from 'sonner';
import { ConfirmationModal } from '@/components/ConfirmationModel/confirmation-modal';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { Switch } from '@/components/ui/switch';
import { Textarea } from '@/components/ui/textarea';
import { tellTemplatesChanged } from '@/hooks/useTemplateList';
import { draftOf, missingIn, newSection, SECTION_FORMS, sectionOf, type SectionDraft, type SectionForm, type SummaryTemplate } from '@/lib/summaryTemplates';

interface SectionFieldsProps {
  section: SectionDraft;
  number: number;
  isLast: boolean;
  onChange: (change: Partial<SectionDraft>) => void;
  /** One place up or down */
  onMove: (step: 1 | -1) => void;
  onRemove: () => void;
}

function SectionFields({ section, number, isLast, onChange, onMove, onRemove }: SectionFieldsProps) {
  return (
    <li className="space-y-2 rounded-card border border-line bg-card p-3">
      <div className="flex items-center gap-1.5">
        <Input
          aria-label={`Heading of section ${number}`} placeholder="Heading" className="min-w-0 flex-1" maxLength={80}
          value={section.title} onChange={(event) => onChange({ title: event.target.value })}
        />
        <Select value={section.form} onValueChange={(form) => onChange({ form: form as SectionForm })}>
          <SelectTrigger aria-label={`Form of section ${number}`} className="w-28"><SelectValue /></SelectTrigger>
          <SelectContent>{SECTION_FORMS.map(([id, name]) => <SelectItem key={id} value={id}>{name}</SelectItem>)}</SelectContent>
        </Select>
        <Button variant="ghost" size="icon" title="Move up" aria-label={`Move section ${number} up`} disabled={number === 1} onClick={() => onMove(-1)}><MoveUp /></Button>
        <Button variant="ghost" size="icon" title="Move down" aria-label={`Move section ${number} down`} disabled={isLast} onClick={() => onMove(1)}><MoveDown /></Button>
        <Button variant="ghost" size="icon" title="Remove" aria-label={`Remove section ${number}`} onClick={onRemove}><Trash2 /></Button>
      </div>
      <Textarea
        aria-label={`Instruction for section ${number}`} placeholder="What belongs here, for example: risks and who takes care of them" rows={2}
        value={section.instruction} onChange={(event) => onChange({ instruction: event.target.value })}
      />
      {section.form === 'table' && (
        <Input
          aria-label={`Columns of section ${number}`} placeholder="Columns, with commas: Owner, Task, Due"
          value={section.columns} onChange={(event) => onChange({ columns: event.target.value })}
        />
      )}
    </li>
  );
}

interface SummaryTemplateEditorProps {
  /** Null for a new one */
  id: string | null;
  template: SummaryTemplate;
  onClose: () => void;
}

export function SummaryTemplateEditor({ id, template, onClose }: SummaryTemplateEditorProps) {
  const [texts, setTexts] = useState(() => ({ name: template.name, description: template.description, instruction: template.instruction ?? '' }));
  const [keepsEmpty, setKeepsEmpty] = useState(!!template.keep_empty_sections);
  const [sections, setSections] = useState(() => template.sections.map(draftOf));
  const [isSaving, setIsSaving] = useState(false);
  const [isLeaving, setIsLeaving] = useState(false);

  const edited: SummaryTemplate = {
    name: texts.name.trim(),
    description: texts.description.trim(),
    instruction: texts.instruction.trim() || null,
    sections: sections.map(sectionOf),
    keep_empty_sections: keepsEmpty,
  };
  const before = useRef(JSON.stringify(edited));
  const missing = missingIn(edited);
  const change = (part: Partial<typeof texts>) => setTexts((all) => ({ ...all, ...part }));
  const move = (index: number, step: 1 | -1) => setSections((all) => {
    const moved = [...all];
    [moved[index], moved[index + step]] = [moved[index + step], moved[index]];
    return moved;
  });

  const leave = () => {
    if (before.current === JSON.stringify(edited)) onClose(); else setIsLeaving(true);
  };
  const save = async () => {
    setIsSaving(true);
    try {
      await invoke('save_summary_template', { id, template: edited });
      tellTemplatesChanged();
      onClose();
    } catch (error) {
      toast.error('Could not save the template', { description: String(error) });
      setIsSaving(false);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => { if (!open) leave(); }}>
      <DialogContent aria-describedby={undefined} className="max-w-2xl">
        <DialogTitle>{id === null ? 'New template' : 'Edit the template'}</DialogTitle>
        <div className="grid grid-cols-2 gap-3">
          <label className="block space-y-1 text-sm">
            Name
            <Input value={texts.name} maxLength={60} onChange={(event) => change({ name: event.target.value })} />
          </label>
          <label className="block space-y-1 text-sm">
            Description
            <Input value={texts.description} placeholder="For the list of templates" onChange={(event) => change({ description: event.target.value })} />
          </label>
        </div>
        <label className="block space-y-1 text-sm">
          Instructions
          <Textarea
            rows={5} value={texts.instruction} onChange={(event) => change({ instruction: event.target.value })}
            placeholder="For example: write a short letter to the client about what was agreed."
          />
          <span className="block text-xs text-ink-muted">What the model should write as a whole. What you do not say here is the same for all templates: short, without tables, with the time after each bullet, and without the tasks if Tandem looks for them. It writes in the language of the summary.</span>
        </label>
        <div className="space-y-2">
          <div className="flex items-center justify-between">
            <h3 className="text-sm font-medium">Sections</h3>
            <Button variant="outline" onClick={() => setSections((all) => [...all, newSection()])}><Plus /> Add section</Button>
          </div>
          {sections.length > 0 && (
            <ol className="space-y-2">
              {sections.map((section, index) => (
                <SectionFields
                  key={section.key} section={section} number={index + 1} isLast={index === sections.length - 1}
                  onChange={(part) => setSections((all) => all.map((other) => (other.key === section.key ? { ...other, ...part } : other)))}
                  onMove={(step) => move(index, step)}
                  onRemove={() => setSections((all) => all.filter(({ key }) => key !== section.key))}
                />
              ))}
            </ol>
          )}
          {sections.length > 0 && (
            <label className="flex items-center justify-between gap-4 text-sm">
              <span>
                Keep empty sections
                <span className="block text-xs text-ink-muted">Otherwise a section is left out if nothing was said about it.</span>
              </span>
              <Switch checked={keepsEmpty} onCheckedChange={setKeepsEmpty} />
            </label>
          )}
        </div>
        <DialogFooter className="items-center">
          {missing && <p className="mr-auto text-xs text-ink-muted">{missing}</p>}
          <Button variant="secondary" onClick={leave}>Cancel</Button>
          <Button disabled={isSaving || missing !== null} onClick={() => void save()}>{isSaving && <Loader2 className="animate-spin" />} Save</Button>
        </DialogFooter>
        <ConfirmationModal
          isOpen={isLeaving} title="Discard the changes" action="Discard" text="Your changes to this template are not saved."
          onCancel={() => setIsLeaving(false)} onConfirm={onClose}
        />
      </DialogContent>
    </Dialog>
  );
}
