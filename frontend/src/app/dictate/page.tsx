'use client';

import React, { Suspense, useEffect, useRef, useState } from 'react';
import { useRouter, useSearchParams } from 'next/navigation';
import { invoke } from '@tauri-apps/api/core';
import { ArrowLeft, FileUp, Plus } from 'lucide-react';
import { toast } from 'sonner';
import { ConfirmationModal } from '@/components/ConfirmationModel/confirmation-modal';
import { ModeEditor } from '@/components/Dictation/ModeEditor';
import { ModeFromFile } from '@/components/Dictation/ModeFromFile';
import { ModeList } from '@/components/Dictation/ModeList';
import { PermissionCard } from '@/components/Dictation/PermissionCard';
import { PresetIcon } from '@/components/Dictation/PresetIcon';
import { TryIt } from '@/components/Dictation/TryIt';
import { EmptyState } from '@/components/Meetings/EmptyState';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Input } from '@/components/ui/input';
import { PageHeader } from '@/components/ui/page-header';
import { SettingsLoading } from '@/components/ui/settings-group';
import { useDictation } from '@/contexts/DictationContext';
import { newMode, PRESETS, replaceMode, type DictationMode } from '@/lib/dictation';
import { shortcutName } from '@/lib/shortcut';
import { cn } from '@/lib/utils';

/** With more modes than this the list has a search */
const FEW_MODES = 8;

function Dictate() {
  const { overview, error, reload, changeModes } = useDictation();
  // In the address, so that Dictate in the sidebar leads back to the list
  const openId = useSearchParams().get('mode');
  const router = useRouter();
  /** Where a click leads: into a mode or back to the list. Null for who comes from the sidebar. */
  const [way, setWay] = useState<'in' | 'back' | null>(null);
  /** The mode that was made just now, as long as it is open */
  const [newId, setNewId] = useState<string | null>(null);
  const [search, setSearch] = useState('');
  const setOpenId = (id: string | null) => {
    setNewId(null);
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

  const add = (added: DictationMode) => {
    changeModes((all) => ({ ...all, modes: [...all.modes, added] }));
    setOpenId(added.id);
    setNewId(added.id);
  };
  /** From a file. The dialog keeps it while it closes */
  const [read, setRead] = useState<{ mode: DictationMode; isOpen: boolean } | null>(null);
  const readFile = async () => {
    try {
      const mode = await invoke<DictationMode | null>('open_dictation_mode');
      if (mode) setRead({ mode, isOpen: true });
    } catch (error) {
      toast.error('The mode was not added', { description: String(error) });
    }
  };
  const saveFile = async (mode: DictationMode) => {
    try {
      const isSaved = await invoke<boolean>('save_dictation_mode', { id: mode.id });
      if (isSaved) toast.success('The file is saved', { description: 'It has no shortcut, no apps and no models: these belong to this Mac.' });
    } catch (error) {
      toast.error('The file was not saved', { description: String(error) });
    }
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
        key={mode.id} mode={mode} isNew={mode.id === newId} others={overview!.modes.modes.filter(({ id }) => id !== mode.id)} onDelete={() => setDeleted(mode)}
        onChange={(next) => changeModes((all) => ({ ...all, modes: replaceMode(all.modes, next) }))}
      />
    );
  } else if (overview) {
    const { change_mode } = overview.settings;
    const hasMany = overview.modes.modes.length > FEW_MODES;
    content = (
      <div className="space-y-4">
        <PermissionCard />
        <TryIt className="rounded-card border border-line bg-card p-4" />
        {hasMany && <Input aria-label="Find a mode" placeholder="Find a mode" value={search} onChange={(event) => setSearch(event.target.value)} />}
        <ModeList modes={overview.modes} search={hasMany ? search : ''} onOpen={setOpenId} onChange={changeModes} onDelete={setDeleted} onSave={saveFile} />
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
                <DropdownMenuItem key={id} onSelect={() => add(newMode(id))} className="items-start">
                  <PresetIcon preset={id} className="mt-0.5" />
                  <span><span className="block">{name}</span><span className="block text-xs text-ink-muted">{description}</span></span>
                </DropdownMenuItem>
              ))}
              <DropdownMenuSeparator />
              <DropdownMenuItem onSelect={readFile}><FileUp /> From a file...</DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        )}
      </PageHeader>
      <div key={mode?.id ?? 'all'} className="min-h-0 flex-1 overflow-y-scroll px-5 pb-6 pt-3">
        {/* Not before the page has changed: the old one stands still */}
        <div className={cn('mx-auto max-w-[720px]', way === (mode ? 'in' : 'back') && ['duration-150 ease-out animate-in fade-in-50', mode ? 'slide-in-from-right-2' : 'slide-in-from-left-2'])}>{content}</div>
      </div>
      <ModeFromFile
        mode={read?.mode ?? null} isOpen={read?.isOpen ?? false} onCancel={() => setRead((last) => last && { ...last, isOpen: false })}
        onAdd={() => { setRead((last) => last && { ...last, isOpen: false }); if (read) add(read.mode); }}
      />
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
