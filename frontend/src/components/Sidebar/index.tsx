'use client';

import React from 'react';
import Link from 'next/link';
import { usePathname } from 'next/navigation';
import { BookA, Boxes, CircleHelp, Home, ListChecks, MessageSquareText, NotebookText, Settings, Users } from 'lucide-react';
import Logo from '@/components/Logo';
import { IconTile } from '@/components/ui/icon-tile';
import { useConfig } from '@/contexts/ConfigContext';
import { useDictation } from '@/contexts/DictationContext';
import { useMeetingStage } from '@/contexts/MeetingStageContext';
import { useSettings } from '@/contexts/SettingsContext';
import { useTasks } from '@/contexts/TasksContext';
import { dueOfUser } from '@/lib/tasks';
import { cn } from '@/lib/utils';
import { RecordingIndicator } from './RecordingIndicator';
import { DownloadProgressToastProvider } from '@/components/shared/DownloadProgressToast';
import { useSidebar } from './SidebarProvider';

const item = (isActive: boolean) => cn(
  'flex h-[35px] w-full shrink-0 items-center gap-2 rounded-xl px-2 text-left text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
  isActive ? 'bg-raised text-ink' : 'text-ink-soft hover:bg-hover hover:text-ink',
);

export default function Sidebar() {
  const pathname = usePathname();
  const { doodlePath, doodleDate } = useSidebar();
  const { isSidebarHidden } = useMeetingStage();
  const { section, openSettings } = useSettings();
  const { isModelsInSidebar } = useConfig();
  // Until it is known, as on a Mac: nothing moves then
  const hasDictation = useDictation().overview?.supported !== false;
  const { tasks, today } = useTasks();
  const due = dueOfUser(tasks ?? [], today).length;

  const page = (href: string, label: string, icon: React.ReactNode, isActive = pathname === href, due = 0) => (
    <Link href={href} aria-current={isActive ? 'page' : undefined} className={item(isActive)}>
      {icon}{label}
      {due > 0 && <span title="Due today or before" className="ml-auto pr-1 text-xs tabular-nums text-ink-muted">{due}<span className="sr-only"> due</span></span>}
    </Link>
  );

  return (
    <aside
      data-tauri-drag-region="deep"
      // Not out of the tree: the downloads in it go on, and nobody else knows how far they are
      className={cn('w-[200px] shrink-0 flex-col border-r border-line bg-sidebar px-3 pb-3 pt-4 macos:pt-[54px]', isSidebarHidden ? 'hidden' : 'flex')}
    >
      <nav aria-label="Main">
        {page('/', 'Home', <IconTile icon={Home} color="orange" />, pathname === '/' || pathname === '/dictations')}
        <div className="h-2.5" />
        {hasDictation && page('/dictate', 'Dictate', <IconTile icon={MessageSquareText} color="blue" />)}
        {page('/meetings', 'Meetings', <IconTile icon={NotebookText} color="blue" />,
          pathname === '/meetings' || pathname === '/meeting-details')}
        {page('/tasks', 'Tasks', <IconTile icon={ListChecks} color="blue" />, pathname === '/tasks', due)}
        {page('/people', 'People', <IconTile icon={Users} color="blue" />)}
        {hasDictation && page('/vocabulary', 'Vocabulary', <IconTile icon={BookA} color="blue" />)}
        {isModelsInSidebar && (
          <button type="button" onClick={() => openSettings('models')} className={item(section === 'models')}>
            <IconTile icon={Boxes} color="blue" /> Models
          </button>
        )}
      </nav>

      <div className="flex-1" />
      <DownloadProgressToastProvider />

      {/* Home has bigger controls for the recording */}
      {pathname !== '/' && <div className="pb-2"><RecordingIndicator /></div>}
      {page('/feedback', 'Help', <IconTile icon={CircleHelp} color="grey" />)}
      <button type="button" onClick={() => openSettings()} className={item(section !== null && !(isModelsInSidebar && section === 'models'))}>
        <IconTile icon={Settings} color="grey" /> Settings
      </button>
      <Logo doodlePath={doodlePath} doodleDate={doodleDate} />
    </aside>
  );
}
