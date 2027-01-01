'use client';

import React, { useCallback, useEffect, useRef, useState } from 'react';
import Link from 'next/link';
import { Search } from 'lucide-react';
import { EmptyState, Pending } from '@/components/Meetings/EmptyState';
import { AddTask } from '@/components/Tasks/AddTask';
import { useTicked } from '@/components/Tasks/taskActions';
import { KeepsFocus, TaskList } from '@/components/Tasks/TaskList';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { PageHeader } from '@/components/ui/page-header';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { useSettings } from '@/contexts/SettingsContext';
import { useTasks } from '@/contexts/TasksContext';
import { useTaskSettings } from '@/hooks/useTaskSettings';
import { byDay, byDoneDay, byOwner, findTasks, type Task } from '@/lib/tasks';

const TABS = { mine: 'Mine', others: 'Others', done: 'Done' };
type Tab = keyof typeof TABS;

/** `showOthers` is there if the others have open tasks */
function NothingHere({ tab, showOthers }: { tab: Tab; showOthers: (() => void) | null }) {
  const { openSettings } = useSettings();
  const isOff = useTaskSettings().settings?.finds_tasks === false;
  if (tab === 'done') return <EmptyState title="Nothing done yet" description="What you tick off stays here for 90 days." />;
  if (tab === 'mine' && showOthers) {
    return (
      <EmptyState title="None of the open tasks is yours" description="Are you “Speaker 1” in a meeting? Give this speaker the name “You” there, and the tasks are yours.">
        <Button variant="secondary" onClick={showOthers}>Show the others</Button>
      </EmptyState>
    );
  }
  return (
    <EmptyState
      title="No open tasks"
      description={<>After a summary Tandem finds what was agreed in the meeting.{isOff && <span className="text-warn-ink"> This is off in Settings &gt; Summary.</span>}</>}
    >
      {isOff && <Button variant="secondary" onClick={() => openSettings('summary')}>Open the settings</Button>}
    </EmptyState>
  );
}

// Kept for the way back from a meeting
let lastVisit: { tab: Tab; search: string; taskId: string } | null = null;

export default function TasksPage() {
  const { tasks, error, reload, show, today } = useTasks();
  const [visit] = useState(lastVisit);
  useEffect(() => { lastVisit = null; }, []);
  const [tab, setTab] = useState<Tab>(visit?.tab ?? 'mine');
  const [search, setSearch] = useState(visit?.search ?? '');
  const { ticked, tick, forget } = useTicked(show);
  const listRef = useRef<HTMLDivElement>(null);
  const onOpen = useCallback((task: Task) => { lastVisit = { tab, search, taskId: task.id }; }, [tab, search]);

  useEffect(() => { listRef.current?.scrollTo({ top: 0 }); }, [tab, search]);
  // After the effect above, which would lose the place
  const isLoaded = tasks !== null;
  useEffect(() => {
    if (isLoaded && visit) document.getElementById(visit.taskId)?.scrollIntoView({ block: 'center' });
  }, [isLoaded, visit]);

  const goTo = (next: Tab) => { forget(); setTab(next); };
  const isOfUser = ({ owner }: Task) => owner?.is_user ?? false;
  const isHere = (task: Task) => {
    if (tab === 'done') return task.state === 'done' || ticked.has(task.id);
    return (task.state === 'open' || ticked.has(task.id)) && (tab === 'mine') === isOfUser(task);
  };
  const here = (tasks ?? []).filter(isHere);
  const found = findTasks(here, search);
  const groups = {
    mine: () => byDay(found, today),
    others: () => byOwner(found, here),
    // At the day from before, also if it is open again
    done: () => byDoneDay(found.map((task) => (ticked.has(task.id) ? { ...task, done_at: ticked.get(task.id)!.done_at } : task))),
  }[tab]();

  let content: React.ReactNode;
  if (!tasks) {
    content = <Pending what="tasks" error={error} reload={reload} />;
  } else if (here.length === 0) {
    const haveOthers = tasks.some((task) => task.state === 'open' && !isOfUser(task));
    content = <NothingHere tab={tab} showOthers={haveOthers ? () => goTo('others') : null} />;
  } else if (found.length === 0) {
    content = (
      <EmptyState title={`Nothing found for “${search.trim()}”`} description="The search looks in the tasks, in the names and in the titles of the meetings.">
        <Button variant="secondary" onClick={() => setSearch('')}>Show all tasks</Button>
      </EmptyState>
    );
  } else {
    content = groups.map(({ key, title, personId, tasks: inGroup }) => (
      <section key={key} className="mt-5 first:mt-0">
        <h2 className="mx-1 mb-2 truncate text-xs font-medium text-ink-muted">
          {personId
            ? <Link href={`/people?id=${personId}`} className="rounded-sm hover:text-ink hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">{title}</Link>
            : title}
        </h2>
        <TaskList tasks={inGroup} today={today} hasOwner={tab === 'done'} show={show} onTick={tick} onOpen={onOpen} />
      </section>
    ));
  }

  return (
    <Tabs value={tab} onValueChange={(next) => goTo(next as Tab)} className="flex h-full flex-col">
      <PageHeader title="Tasks">
        {tasks && tasks.length > 0 && (
          <div className="relative w-64">
            <Search className="absolute left-2.5 top-[7px] size-3.5 text-ink-muted" />
            <Input
              aria-label="Search tasks" placeholder="Search" value={search}
              onChange={(event) => setSearch(event.target.value)} className="rounded-full pl-8 pr-3"
            />
          </div>
        )}
      </PageHeader>
      <div className="px-5 py-1">
        <div className="mx-auto max-w-[720px]">
          <TabsList aria-label="Tasks">
            {Object.entries(TABS).map(([id, label]) => <TabsTrigger key={id} value={id} className="px-3">{label}</TabsTrigger>)}
          </TabsList>
        </div>
      </div>
      <div ref={listRef} className="min-h-0 flex-1 overflow-y-scroll px-5 pb-6 pt-3">
        <TabsContent value={tab} className="mx-auto mt-0 max-w-[720px]">
          <KeepsFocus>
            {/* What is added would not be found */}
            {tab === 'mine' && tasks && !search.trim() && <div className="mb-5"><AddTask meetingId={null} /></div>}
            {content}
          </KeepsFocus>
        </TabsContent>
      </div>
      <p role="status" className="sr-only">{tasks && search.trim() ? `${found.length} ${found.length === 1 ? 'task' : 'tasks'} found` : ''}</p>
    </Tabs>
  );
}
