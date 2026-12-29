import React, { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { AppWindow } from 'lucide-react';
import { ProgramIcon } from '@/components/Dictation/ProgramIcon';
import {
  DropdownMenuItem,
  DropdownMenuPortal,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
} from '@/components/ui/dropdown-menu';

interface Program { id: string; name: string }

/** A part of the menu of a meeting: the programs of this Mac that open a Markdown file. */
export function OpenIn({ disabled, onOpen }: { disabled: boolean; onOpen: (program: string) => void }) {
  /** Null until they are known */
  const [programs, setPrograms] = useState<Program[] | null>(null);
  const load = async () => {
    try {
      setPrograms(await invoke<Program[]>('list_programs', { markdown: true }));
    } catch (error) {
      console.error('Failed to list the programs for Markdown:', error);
      setPrograms([]);
    }
  };
  return (
    <DropdownMenuSub onOpenChange={(open) => { if (open) void load(); }}>
      <DropdownMenuSubTrigger disabled={disabled} className="data-[disabled]:pointer-events-none data-[disabled]:opacity-40"><AppWindow /> Open in</DropdownMenuSubTrigger>
      <DropdownMenuPortal>
        <DropdownMenuSubContent className="max-h-72 max-w-64 overflow-y-auto">
          {programs?.map(({ id, name }) => (
            <DropdownMenuItem key={id} onSelect={() => onOpen(id)}>
              <ProgramIcon id={id} /> <span className="truncate" title={name}>{name}</span>
            </DropdownMenuItem>
          ))}
          {!programs?.length && <DropdownMenuItem disabled>{programs ? 'No program opens Markdown files' : 'Loading...'}</DropdownMenuItem>}
        </DropdownMenuSubContent>
      </DropdownMenuPortal>
    </DropdownMenuSub>
  );
}
