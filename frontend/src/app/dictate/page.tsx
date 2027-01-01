'use client';

import React, { Suspense, useEffect, useRef, useState } from 'react';
import { useRouter, useSearchParams } from 'next/navigation';
import { invoke } from '@tauri-apps/api/core';
import { Ellipsis, FileUp, Plus } from 'lucide-react';
import { toast } from 'sonner';
import { ConfirmationModal } from '@/components/ConfirmationModel/confirmation-modal';
import { ModeEditor } from '@/components/Dictation/ModeEditor';
import { ModeFromFile } from '@/components/Dictation/ModeFromFile';
import { ModeActions, type ModeHandlers } from '@/components/Dictation/ModeList';
import { ModePicker, ModeTabs } from '@/components/Dictation/ModeTabs';
import { PermissionCard } from '@/components/Dictation/PermissionCard';
import { PresetIcon } from '@/components/Dictation/PresetIcon';
import { TryIt } from '@/components/Dictation/TryIt';
import { EmptyState } from '@/components/Meetings/EmptyState';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { PageHeader } from '@/components/ui/page-header';
import { SettingsLoading } from '@/components/ui/settings-group';
import { Tabs, TabsContent } from '@/components/ui/tabs';
import { useDictation } from '@/contexts/DictationContext';
import { copyMode, newMode, PRESETS, replaceMode, type DictationMode } from '@/lib/dictation';
import { shortcutName } from '@/lib/shortcut';
import { cn } from '@/lib/utils';

function Dictate() {
  const { overview, error, reload, changeModes } = useDictation();
  const askedId = useSearchParams().get('mode');
  const router = useRouter();
  /** The mode that was made just now, as long as it is open */
  const [newId, setNewId] = useState<string | null>(null);
  /** The page itself does not fade in, only another mode */
  const [hasMoved, setHasMoved] = useState(false);
  const [deleted, setDeleted] = useState<DictationMode | null>(null);
  const all = overview?.supported ? overview.modes : null;
  const mode = all?.modes.find(({ id }) => id === askedId) ?? all?.modes.find(({ id }) => id === all.active) ?? all?.modes[0];
  const openId = mode?.id;
  const show = (id: string) => router.replace(`/dictate?mode=${id}`);
  const open = (id: string) => {
    setNewId(null);
    setHasMoved(true);
    show(id);
  };
  // The address says which one is open. So it stays open when a shortcut makes another mode the active one.
  useEffect(() => { if (openId && openId !== askedId) show(openId); }, [openId, askedId]);
  const scroller = useRef<HTMLDivElement>(null);
  useEffect(() => { if (scroller.current) scroller.current.scrollTop = 0; }, [openId]);

  const add = (added: DictationMode, isNew = true) => {
    changeModes((all) => ({ ...all, modes: [...all.modes, added] }));
    open(added.id);
    if (isNew) setNewId(added.id);
  };
  /** From a file. The dialog keeps it while it closes */
  const [read, setRead] = useState<{ mode: DictationMode; isOpen: boolean } | null>(null);
  const readFile = async () => {
    try {
      const mode = await invoke<DictationMode | null>('open_dictation_mode');
      if (mode) setRead({ mode, isOpen: true });
    } catch (error) {
      toast.error('Could not add the mode', { description: String(error), duration: 10_000 });
    }
  };
  const saveFile = async (mode: DictationMode) => {
    try {
      const isSaved = await invoke<boolean>('save_dictation_mode', { id: mode.id });
      if (isSaved) toast.success('The file is saved', { description: 'It has no shortcut, no apps and no models: these belong to this Mac.' });
    } catch (error) {
      toast.error('Could not save the file', { description: String(error) });
    }
  };
  const remove = () => {
    const id = deleted?.id;
    changeModes((all) => {
      const modes = all.modes.filter((other) => other.id !== id);
      return { active: all.active === id ? modes[0].id : all.active, modes };
    });
    setDeleted(null);
  };
  const handlers: ModeHandlers = { onChange: changeModes, onDuplicate: (mode) => add(copyMode(mode), false), onDelete: setDeleted, onSave: saveFile };

  let content: React.ReactNode = null;
  if (overview && !overview.supported) {
    content = <EmptyState title="Dictation needs macOS" description="Tandem records and transcribes meetings on this computer." />;
  } else if (!overview && !error) {
    content = <SettingsLoading>Loading the modes...</SettingsLoading>;
  } else if (!overview) {
    content = (
      <EmptyState title="Could not load the modes" description={<span className="selectable break-words">{error}</span>}>
        <Button variant="secondary" onClick={reload}>Try again</Button>
      </EmptyState>
    );
  }
  const nextKeys = overview?.settings.change_mode;

  return (
    <div className="flex h-full flex-col">
      <PageHeader title="Dictate">
        {all && mode && (
          <DropdownMenu>
            <DropdownMenuTrigger asChild><Button variant="glass" size="icon" title={`More for ${mode.name}`}><Ellipsis /></Button></DropdownMenuTrigger>
            <DropdownMenuContent align="end"><ModeActions modes={all} mode={mode} isInLine {...handlers} /></DropdownMenuContent>
          </DropdownMenu>
        )}
      </PageHeader>
      {all && mode ? (
        <Tabs value={mode.id} onValueChange={open} className="flex min-h-0 flex-1 flex-col">
          <div className="px-5 py-1">
            <div className="mx-auto flex max-w-[720px] items-center gap-1">
              <ModeTabs modes={all} chosen={mode.id} {...handlers} />
              <DropdownMenu>
                <DropdownMenuTrigger asChild><Button variant="ghost" size="icon" title="New mode" className="shrink-0"><Plus /></Button></DropdownMenuTrigger>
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
              {all.modes.length > 1 && (
                <ModePicker
                  modes={all} onOpen={open} {...handlers}
                  hint={nextKeys && `${shortcutName(nextKeys)} switches to the next mode, also while you speak.`}
                />
              )}
            </div>
          </div>
          <div ref={scroller} className="min-h-0 flex-1 overflow-y-scroll px-5 pb-6 pt-3">
            <div className="mx-auto max-w-[720px] space-y-4">
              {/* About every mode, so above the one that is open. Both go when they have done their work. */}
              <PermissionCard />
              <TryIt className="rounded-card border border-line bg-card p-4" />
              <TabsContent value={mode.id} className="mt-0">
                {/* A new editor for each mode: what was typed in the last one is saved there when it goes */}
                <div key={mode.id} className={cn(hasMoved && 'duration-150 ease-out animate-in fade-in-50')}>
                  <ModeEditor
                    mode={mode} isNew={mode.id === newId} others={all.modes.filter(({ id }) => id !== mode.id)} onDelete={() => setDeleted(mode)}
                    onChange={(next) => changeModes((all) => ({ ...all, modes: replaceMode(all.modes, next) }))}
                  />
                </div>
              </TabsContent>
            </div>
          </div>
        </Tabs>
      ) : (
        <div className="min-h-0 flex-1 overflow-y-scroll px-5 pb-6 pt-3"><div className="mx-auto max-w-[720px]">{content}</div></div>
      )}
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
