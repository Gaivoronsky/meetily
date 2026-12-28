import React from 'react';
import { Check, ChevronRight, Copy, Ellipsis, Globe, MoveDown, MoveUp, Trash2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { presetName, usesModel, type DictationMode, type DictationModes } from '@/lib/dictation';
import { shortcutKeycaps } from '@/lib/shortcut';
import { useLanguageModelName } from './languageModel';
import { PresetIcon } from './PresetIcon';
import { ProgramIcon } from './ProgramIcon';

interface ModeListProps {
  modes: DictationModes;
  onOpen: (id: string) => void;
  onChange: (change: (modes: DictationModes) => DictationModes) => void;
  onDelete: (mode: DictationMode) => void;
}

function move(modes: DictationMode[], from: number, to: number) {
  const next = [...modes];
  next.splice(to, 0, ...next.splice(from, 1));
  return next;
}

export function ModeList({ modes, onOpen, onChange, onDelete }: ModeListProps) {
  const { active, modes: list } = modes;
  const modelName = useLanguageModelName();
  return (
    <ul className="space-y-2">
      {list.map((mode, index) => (
        <li key={mode.id} className="relative flex min-h-[60px] items-center gap-3 rounded-card border border-line bg-card py-2.5 pl-4 pr-2.5 hover:bg-raised">
          <PresetIcon preset={mode.preset} />
          <div className="min-w-0 flex-1">
            <button
              id={`mode-${mode.id}`} type="button" onClick={() => onOpen(mode.id)}
              title={mode.name} className="flex max-w-full items-center gap-2 font-medium after:absolute after:inset-0 after:rounded-card focus-visible:outline-none focus-visible:after:ring-2 focus-visible:after:ring-ring"
            >
              <span className="min-w-0 truncate">{mode.name}</span>
              {mode.id === active && <span title="Used where no other mode fits" className="size-2 shrink-0 rounded-full bg-ok"><span className="sr-only">Active</span></span>}
            </button>
            <p className="mt-0.5 truncate text-ctl text-ink-muted">
              {[mode.name !== presetName(mode.preset) && presetName(mode.preset), usesModel(mode) ? modelName(mode.language_model) : 'On this Mac'].filter(Boolean).join(' · ')}
            </p>
          </div>
          {mode.shortcut && <span className="text-ctl text-ink-muted">{shortcutKeycaps(mode.shortcut).join('')}</span>}
          <span className="flex items-center gap-1">
            {mode.apps.slice(0, 4).map((id) => <ProgramIcon key={id} id={id} className="size-4" />)}
            {mode.sites.length > 0 && <Globe aria-label={mode.sites.join(', ')} className="size-4 text-ink-muted" />}
          </span>
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost" size="icon" title={`More for ${mode.name}`} className="relative"><Ellipsis /></Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              <DropdownMenuItem disabled={mode.id === active} onSelect={() => onChange((all) => ({ ...all, active: mode.id }))}><Check /> Make active</DropdownMenuItem>
              <DropdownMenuItem onSelect={() => onChange((all) => ({ ...all, modes: [...all.modes, { ...mode, id: crypto.randomUUID(), name: `${mode.name} copy`.slice(0, 40), shortcut: null, apps: [], sites: [] }] }))}><Copy /> Duplicate</DropdownMenuItem>
              <DropdownMenuItem disabled={index === 0} onSelect={() => onChange((all) => ({ ...all, modes: move(all.modes, index, index - 1) }))}><MoveUp /> Move up</DropdownMenuItem>
              <DropdownMenuItem disabled={index === list.length - 1} onSelect={() => onChange((all) => ({ ...all, modes: move(all.modes, index, index + 1) }))}><MoveDown /> Move down</DropdownMenuItem>
              <DropdownMenuSeparator />
              <DropdownMenuItem disabled={list.length === 1} onSelect={() => onDelete(mode)}><Trash2 /> Delete</DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
          <ChevronRight aria-hidden="true" className="size-4 text-ink-faint" />
        </li>
      ))}
    </ul>
  );
}
