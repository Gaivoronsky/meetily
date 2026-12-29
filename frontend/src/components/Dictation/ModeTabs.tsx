import React, { useEffect, useRef, useState } from 'react';
import { ChevronDown } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { TabsList, TabsTrigger } from '@/components/ui/tabs';
import type { DictationModes } from '@/lib/dictation';
import { ActiveDot, ModeActions, ModeList, PointerMenu, type ModeHandlers } from './ModeList';
import { ModeIcon } from './PresetIcon';

/** The modes as tabs, in one line that scrolls sideways. Inside of `Tabs`, whose value is the ID of a mode. */
export function ModeTabs({ modes, chosen, ...handlers }: ModeHandlers & { modes: DictationModes; chosen: string }) {
  const strip = useRef<HTMLDivElement>(null);
  const chosenTab = () => strip.current?.querySelector<HTMLElement>('[role=tab][data-state=active]');
  const place = modes.modes.findIndex(({ id }) => id === chosen);
  // Also after it was moved, or added at the end
  useEffect(() => { chosenTab()?.scrollIntoView({ block: 'nearest', inline: 'nearest' }); }, [chosen, place]);
  /** Where a right click has opened the menu of a mode */
  const [menu, setMenu] = useState<{ id: string; left: number; top: number } | null>(null);
  const openMenu = (event: React.MouseEvent, id: string) => {
    event.preventDefault();
    const { left = 0, top = 0 } = strip.current?.getBoundingClientRect() ?? {};
    setMenu({ id, left: event.clientX - left, top: event.clientY - top });
  };
  const menuMode = modes.modes.find(({ id }) => id === menu?.id);
  return (
    <div ref={strip} className="relative flex min-w-0">
      <TabsList aria-label="Modes" className="flex h-8 min-w-0 overflow-x-auto overscroll-x-contain [&::-webkit-scrollbar]:hidden">
        {modes.modes.map((mode) => (
          <TabsTrigger key={mode.id} value={mode.id} title={mode.name} onContextMenu={(event) => openMenu(event, mode.id)} className="max-w-[180px] shrink-0 scroll-mx-6 px-3 text-sm focus-visible:ring-inset">
            <ModeIcon mode={mode} className="text-current" />
            <span className="truncate">{mode.name}</span>
            {mode.id === modes.active && <ActiveDot />}
          </TabsTrigger>
        ))}
      </TabsList>
      {/* Not in the tab, which would take the keys of the menu for its own. The focus goes to the open tab: another one would open with it. */}
      {menu && menuMode && (
        <PointerMenu left={menu.left} top={menu.top} onClose={() => setMenu(null)} onCloseAutoFocus={() => chosenTab()?.focus({ preventScroll: true })}>
          <ModeActions modes={modes} mode={menuMode} isInLine {...handlers} />
        </PointerMenu>
      )}
    </div>
  );
}

interface ModePickerProps extends ModeHandlers {
  modes: DictationModes;
  onOpen: (id: string) => void;
  /** Below the list */
  hint?: string | null;
}

/** All modes with what they use, to find one, to put them in order and to change them */
export function ModePicker({ modes, onOpen, hint, onDelete, ...handlers }: ModePickerProps) {
  const [isOpen, setIsOpen] = useState(false);
  const [search, setSearch] = useState('');
  return (
    <Popover open={isOpen} onOpenChange={(open) => { setIsOpen(open); if (open) setSearch(''); }}>
      <PopoverTrigger asChild><Button variant="ghost" className="shrink-0">All modes <ChevronDown /></Button></PopoverTrigger>
      <PopoverContent align="end" className="flex max-h-[min(560px,var(--radix-popover-content-available-height))] w-[460px] flex-col p-0">
        <div className="p-2"><Input aria-label="Find a mode" placeholder="Find a mode" value={search} onChange={(event) => setSearch(event.target.value)} /></div>
        <div className="min-h-0 flex-1 overflow-y-scroll pb-2 pl-2">
          <ModeList
            modes={modes} search={search} onOpen={(id) => { setIsOpen(false); onOpen(id); }}
            // The question comes instead of the list
            onDelete={(mode) => { setIsOpen(false); onDelete(mode); }} {...handlers}
          />
        </div>
        {hint && <p className="border-t px-3 py-2 text-xs text-ink-muted">{hint}</p>}
      </PopoverContent>
    </Popover>
  );
}
