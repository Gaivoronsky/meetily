import React, { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import type { DictationMode } from '@/lib/dictation';
import { cn } from '@/lib/utils';
import { MODE_ICONS, ModeIcon } from './PresetIcon';

const choice = 'flex size-8 items-center justify-center rounded-md hover:bg-hover focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring';

/** The picture of a mode in the lists */
export function IconPicker({ mode, onChange }: { mode: DictationMode; onChange: (icon: string | null) => void }) {
  const [isOpen, setIsOpen] = useState(false);
  const choose = (icon: string | null) => { onChange(icon); setIsOpen(false); };
  return (
    <Popover open={isOpen} onOpenChange={setIsOpen} modal>
      <PopoverTrigger asChild>
        <Button variant="outline" size="icon" title="Change the icon" className="size-7"><ModeIcon mode={mode} className="text-ink" /></Button>
      </PopoverTrigger>
      <PopoverContent align="end" className="w-auto p-2">
        <div className="grid grid-cols-6 gap-1">
          <button type="button" title="Icon of the preset" aria-pressed={!mode.icon} onClick={() => choose(null)} className={cn(choice, !mode.icon && 'bg-raised')}>
            <ModeIcon mode={{ preset: mode.preset, icon: null }} />
          </button>
          {Object.entries(MODE_ICONS).map(([name, Icon]) => (
            <button key={name} type="button" title={name} aria-label={name} aria-pressed={mode.icon === name} onClick={() => choose(name)} className={cn(choice, mode.icon === name && 'bg-raised')}>
              <Icon aria-hidden="true" className="size-4" />
            </button>
          ))}
        </div>
      </PopoverContent>
    </Popover>
  );
}
