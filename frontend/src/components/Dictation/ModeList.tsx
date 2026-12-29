import React, { useRef, useState } from 'react';
import { Check, ChevronRight, Copy, Ellipsis, FileDown, Globe, GripVertical, LayoutGrid, MoveDown, MoveLeft, MoveRight, MoveUp, Trash2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { CATEGORIES, localModelName, presetName, usesModel, voiceCompany, type DictationMode, type DictationModes } from '@/lib/dictation';
import { shortcutKeycaps } from '@/lib/shortcut';
import { cn } from '@/lib/utils';
import { useLanguageModelName } from './languageModel';
import { ModeIcon } from './PresetIcon';
import { ProgramIcon } from './ProgramIcon';

/** What can be done with a mode without opening it */
export interface ModeHandlers {
  onChange: (change: (modes: DictationModes) => DictationModes) => void;
  onDuplicate: (mode: DictationMode) => void;
  onDelete: (mode: DictationMode) => void;
  /** As a file, for somebody else */
  onSave: (mode: DictationMode) => void;
}

interface ModeListProps extends ModeHandlers {
  modes: DictationModes;
  /** Only modes with this in their name or preset */
  search?: string;
  onOpen: (id: string) => void;
}

function move(modes: DictationMode[], from: number, to: number) {
  const next = [...modes];
  next.splice(to, 0, ...next.splice(from, 1));
  return next;
}

/** The items of the menu of a mode, the same in the list, at its tab and in the header */
export function ModeActions({ modes: { active, modes: list }, mode, isInLine = false, onChange, onDuplicate, onDelete, onSave }: ModeHandlers & { modes: DictationModes; mode: DictationMode; isInLine?: boolean }) {
  const index = list.findIndex(({ id }) => id === mode.id);
  const moveBy = (step: number) => onChange((all) => ({ ...all, modes: move(all.modes, index, index + step) }));
  return (
    <>
      <DropdownMenuItem disabled={mode.id === active} onSelect={() => onChange((all) => ({ ...all, active: mode.id }))}><Check /> Make active</DropdownMenuItem>
      <DropdownMenuItem onSelect={() => onDuplicate(mode)}><Copy /> Duplicate</DropdownMenuItem>
      <DropdownMenuItem onSelect={() => onSave(mode)}><FileDown /> Save as file...</DropdownMenuItem>
      <DropdownMenuItem disabled={index === 0} onSelect={() => moveBy(-1)}>{isInLine ? <MoveLeft /> : <MoveUp />} {isInLine ? 'Move left' : 'Move up'}</DropdownMenuItem>
      <DropdownMenuItem disabled={index === list.length - 1} onSelect={() => moveBy(1)}>{isInLine ? <MoveRight /> : <MoveDown />} {isInLine ? 'Move right' : 'Move down'}</DropdownMenuItem>
      <DropdownMenuSeparator />
      <DropdownMenuItem disabled={list.length === 1} onSelect={() => onDelete(mode)}><Trash2 /> Delete</DropdownMenuItem>
    </>
  );
}

interface PointerMenuProps { left: number; top: number; onClose: () => void; onCloseAutoFocus: () => void; children: React.ReactNode }

/** The menu of a right click, at this point of the element around it */
export function PointerMenu({ left, top, onClose, onCloseAutoFocus, children }: PointerMenuProps) {
  return (
    <DropdownMenu open onOpenChange={(isOpen) => { if (!isOpen) onClose(); }}>
      <DropdownMenuTrigger asChild><span aria-hidden="true" className="pointer-events-none absolute" style={{ left, top }} /></DropdownMenuTrigger>
      {/* Beside the pointer: the release of the button would choose what is below it */}
      <DropdownMenuContent side="right" align="start" sideOffset={2} onCloseAutoFocus={(event) => { event.preventDefault(); onCloseAutoFocus(); }}>{children}</DropdownMenuContent>
    </DropdownMenu>
  );
}

export const ActiveDot = () => <span title="Used where no other mode fits" className="size-2 shrink-0 rounded-full bg-ok"><span className="sr-only">Active</span></span>;

export function ModeList({ modes, search = '', onOpen, ...handlers }: ModeListProps) {
  const { active, modes: list } = modes;
  const { onChange } = handlers;
  const modelName = useLanguageModelName();
  const rows = useRef<HTMLUListElement>(null);
  const wanted = search.trim().toLowerCase();
  const isWanted = ({ name, preset }: DictationMode) => `${name} ${presetName(preset)}`.toLowerCase().includes(wanted);
  /** Where a right click has opened the menu of a mode, from the corner of its row */
  const [menu, setMenu] = useState<{ id: string; left: number; top: number } | null>(null);
  /** The row under the pointer, how far it was moved, and where it would go */
  const [drag, setDrag] = useState<{ from: number; to: number; distance: number; step: number } | null>(null);
  const start = (event: React.PointerEvent<HTMLElement>, from: number) => {
    const boxes = Array.from(rows.current?.children ?? []).map((row) => row.getBoundingClientRect());
    if (event.button !== 0 || boxes.length < 2) return;
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    const step = boxes[1].top - boxes[0].top;
    const handle = event.currentTarget;
    const scroller = handle.closest('.overflow-y-scroll');
    const [startY, startScroll] = [event.clientY, scroller?.scrollTop ?? 0];
    let y = startY;
    let frame = 0;
    const now = () => {
      const moved = y - startY + (scroller?.scrollTop ?? 0) - startScroll;
      const distance = Math.min((boxes.length - 1 - from) * step, Math.max(-from * step, moved));
      return { from, to: from + Math.round(distance / step), distance, step };
    };
    // Near an edge the list goes on
    const follow = () => {
      const box = scroller?.getBoundingClientRect();
      if (scroller && box) scroller.scrollTop += y > box.bottom - 40 ? 8 : y < box.top + 40 ? -8 : 0;
      setDrag(now());
      frame = requestAnimationFrame(follow);
    };
    const onMove = (next: PointerEvent) => { y = next.clientY; };
    const end = (isDropped: boolean) => {
      cancelAnimationFrame(frame);
      handle.removeEventListener('pointermove', onMove);
      handle.removeEventListener('pointerup', onUp);
      handle.removeEventListener('pointercancel', onCancel);
      window.removeEventListener('keydown', onKey, true);
      setDrag(null);
      const { to } = now();
      if (isDropped && to !== from) onChange((all) => ({ ...all, modes: move(all.modes, from, to) }));
    };
    const onUp = (last: PointerEvent) => { y = last.clientY; end(true); };
    const onCancel = () => end(false);
    const onKey = (key: KeyboardEvent) => {
      if (key.key !== 'Escape') return;
      key.stopPropagation();
      end(false);
    };
    handle.addEventListener('pointermove', onMove);
    handle.addEventListener('pointerup', onUp);
    handle.addEventListener('pointercancel', onCancel);
    window.addEventListener('keydown', onKey, true);
    frame = requestAnimationFrame(follow);
  };
  /** The others make room */
  const offset = (index: number) => {
    if (!drag) return 0;
    if (index === drag.from) return drag.distance;
    if (index > drag.from && index <= drag.to) return -drag.step;
    if (index < drag.from && index >= drag.to) return drag.step;
    return 0;
  };
  const openMenu = (event: React.MouseEvent<HTMLElement>, id: string) => {
    event.preventDefault();
    // The menus are in the row only for React
    if (!event.currentTarget.contains(event.target as Node)) return;
    const row = event.currentTarget.getBoundingClientRect();
    setMenu({ id, left: event.clientX - row.left, top: event.clientY - row.top });
  };
  if (!list.some(isWanted)) return <p role="status" className="py-4 text-center text-ink-muted">There is no mode with this name.</p>;
  return (
    <ul ref={rows} className="space-y-2">
      {list.map((mode, index) => isWanted(mode) && (
        <li
          key={mode.id} onContextMenu={(event) => openMenu(event, mode.id)} style={drag ? { transform: `translateY(${offset(index)}px)` } : undefined}
          className={cn(
            'group relative flex min-h-[60px] items-center gap-3 rounded-card border border-line bg-card py-2.5 pl-4 pr-2.5',
            !drag && 'hover:bg-raised',
            drag && (drag.from === index ? 'z-10 bg-popover' : 'transition-transform duration-150 motion-reduce:transition-none'),
          )}
        >
          {list.length > 1 && !wanted && (
            // The menu does the same for the keyboard
            <span aria-hidden="true" onPointerDown={(event) => start(event, index)} className="absolute inset-y-0 left-0 z-10 flex w-4 cursor-grab touch-none items-center text-ink-faint opacity-0 active:cursor-grabbing group-hover:opacity-100">
              <GripVertical className="size-3.5" />
            </span>
          )}
          <ModeIcon mode={mode} />
          <div className="min-w-0 flex-1">
            <button
              id={`mode-${mode.id}`} type="button" onClick={() => onOpen(mode.id)}
              title={mode.name} className="flex max-w-full items-center gap-2 font-medium after:absolute after:inset-0 after:rounded-card focus-visible:outline-none focus-visible:after:ring-2 focus-visible:after:ring-ring"
            >
              <span className="min-w-0 truncate">{mode.name}</span>
              {mode.id === active && <ActiveDot />}
            </button>
            <p className="mt-0.5 truncate text-ctl text-ink-muted">
              {[mode.name !== presetName(mode.preset) && presetName(mode.preset), voiceCompany(mode) ?? localModelName(mode), usesModel(mode) ? modelName(mode.language_model) : !voiceCompany(mode) && 'On this Mac'].filter(Boolean).join(' · ')}
            </p>
          </div>
          {mode.shortcut && <span className="text-ctl text-ink-muted">{shortcutKeycaps(mode.shortcut).join('')}</span>}
          <span className="flex items-center gap-1">
            {mode.apps.slice(0, 4).map((id) => <ProgramIcon key={id} id={id} className="size-4" />)}
            {mode.categories.length > 0 && <LayoutGrid aria-label={CATEGORIES.filter(({ id }) => mode.categories.includes(id)).map(({ name }) => name).join(', ')} className="size-4 text-ink-muted" />}
            {mode.sites.length > 0 && <Globe aria-label={mode.sites.join(', ')} className="size-4 text-ink-muted" />}
          </span>
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost" size="icon" title={`More for ${mode.name}`} className="relative"><Ellipsis /></Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end"><ModeActions modes={modes} mode={mode} {...handlers} /></DropdownMenuContent>
          </DropdownMenu>
          {menu?.id === mode.id && (
            <PointerMenu left={menu.left} top={menu.top} onClose={() => setMenu(null)} onCloseAutoFocus={() => document.getElementById(`mode-${mode.id}`)?.focus({ preventScroll: true })}>
              <ModeActions modes={modes} mode={mode} {...handlers} />
            </PointerMenu>
          )}
          <ChevronRight aria-hidden="true" className="size-4 text-ink-faint" />
        </li>
      ))}
    </ul>
  );
}
