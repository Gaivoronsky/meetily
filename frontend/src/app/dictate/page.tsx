'use client';

import React, { Suspense, useEffect, useRef, useState } from 'react';
import { useRouter, useSearchParams } from 'next/navigation';
import { ArrowLeft, Plus } from 'lucide-react';
import { ConfirmationModal } from '@/components/ConfirmationModel/confirmation-modal';
import { ModeEditor } from '@/components/Dictation/ModeEditor';
import { ModeList } from '@/components/Dictation/ModeList';
import { PermissionCard } from '@/components/Dictation/PermissionCard';
import { PresetIcon } from '@/components/Dictation/PresetIcon';
import { TryIt } from '@/components/Dictation/TryIt';
import { EmptyState } from '@/components/Meetings/EmptyState';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { PageHeader } from '@/components/ui/page-header';
import { SettingsLoading } from '@/components/ui/settings-group';
import { useDictation } from '@/contexts/DictationContext';
import { newMode, PRESETS, replaceMode, type DictationMode, type Preset } from '@/lib/dictation';
import { shortcutName } from '@/lib/shortcut';
import { cn } from '@/lib/utils';

function Dictate() {
  const { overview, error, reload, changeModes } = useDictation();
  // In the address, so that Dictate in the sidebar leads back to the list
  const openId = useSearchParams().get('mode');
  const router = useRouter();
  /** Where a click leads: into a mode or back to the list. Null for who comes from the sidebar. */
  const [way, setWay] = useState<'in' | 'back' | null>(null);
  const setOpenId = (id: string | null) => {
    setWay(id ? 'in' : 'back');
    router.push(id ? `/dictate?mode=${id}` : '/dictate');
  };
  const back = useRef<HTMLButtonElement>(null);
  const lastId = useRef<string | null>(null);
  useEffect(() => {
    if (openId) back.current?.focus({ preventScroll: true });
    else if (lastId.current) document.getElementById(`mode-${lastId.current}`)?.focus();
    lastId.current = openId;
  }, [openId]);
  const [deleted, setDeleted] = useState<DictationMode | null>(null);
  const mode = overview?.modes.modes.find(({ id }) => id === openId);

  const add = (preset: Preset) => {
    const added = newMode(preset);
    changeModes((all) => ({ ...all, modes: [...all.modes, added] }));
    setOpenId(added.id);
  };
  const remove = () => {
    const id = deleted?.id;
    changeModes((all) => {
      const modes = all.modes.filter((other) => other.id !== id);
      return { active: all.active === id ? modes[0].id : all.active, modes };
    });
    setDeleted(null);
    if (openId) setOpenId(null);
  };

  let content: React.ReactNode = null;
  if (overview && !overview.supported) {
    content = <EmptyState title="Dictation needs macOS" description="Meetily records and transcribes meetings on this computer." />;
  } else if (mode) {
    content = (
      <ModeEditor
        key={mode.id} mode={mode} others={overview!.modes.modes.filter(({ id }) => id !== mode.id)} onDelete={() => setDeleted(mode)}
        onChange={(next) => changeModes((all) => ({ ...all, modes: replaceMode(all.modes, next) }))}
      />
    );
  } else if (overview) {
    const { change_mode } = overview.settings;
    content = (
      <div className="space-y-4">
        <PermissionCard />
        <TryIt className="rounded-card border border-line bg-card p-4" />
        <ModeList modes={overview.modes} onOpen={setOpenId} onChange={changeModes} onDelete={setDeleted} />
        {change_mode && overview.modes.modes.length > 1 && (
          <p className="text-center text-ctl text-ink-muted">{shortcutName(change_mode)} switches to the next mode, also while you speak.</p>
        )}
      </div>
    );
  } else if (!error) {
    content = <SettingsLoading>Loading the modes...</SettingsLoading>;
  } else {
    content = (
      <EmptyState title="Could not load the modes" description={<span className="selectable break-words">{error}</span>}>
        <Button variant="secondary" onClick={reload}>Try again</Button>
      </EmptyState>
    );
  }

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title={mode?.name ?? 'Dictate'}
        leading={mode && <Button ref={back} variant="glass" size="icon" title="All modes" onClick={() => setOpenId(null)}><ArrowLeft /></Button>}
      >
        {!mode && overview?.supported && (
          <DropdownMenu>
            <DropdownMenuTrigger asChild><Button variant="glass" size="icon" title="New mode"><Plus /></Button></DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-72">
              <DropdownMenuLabel>New mode</DropdownMenuLabel>
              {PRESETS.map(({ id, name, description }) => (
                <DropdownMenuItem key={id} onSelect={() => add(id)} className="items-start">
                  <PresetIcon preset={id} className="mt-0.5" />
                  <span><span className="block">{name}</span><span className="block text-xs text-ink-muted">{description}</span></span>
                </DropdownMenuItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenu>
        )}
      </PageHeader>
      <div key={mode?.id ?? 'all'} className="min-h-0 flex-1 overflow-y-scroll px-5 pb-6 pt-3">
        {/* Not before the page has changed: the old one stands still */}
        <div className={cn('mx-auto max-w-[720px]', way === (mode ? 'in' : 'back') && ['duration-150 ease-out animate-in fade-in-50', mode ? 'slide-in-from-right-2' : 'slide-in-from-left-2'])}>{content}</div>
      </div>
      <ConfirmationModal
        isOpen={deleted !== null} onCancel={() => setDeleted(null)} onConfirm={remove}
        text={`The mode “${deleted?.name ?? ''}” will be deleted. Its dictations stay in the history.`}
      />
    </div>
  );
}

export default function DictatePage() {
  return <Suspense><Dictate /></Suspense>;
}
