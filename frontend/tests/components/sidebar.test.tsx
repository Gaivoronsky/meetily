import React, { useEffect } from 'react';
import { afterAll, afterEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { Mark } from '../../src/components/Mark';
import { dayOf } from '../../src/lib/tasks';

const paths = [
  'next/navigation', 'next/link', '../../src/contexts/ConfigContext', '../../src/contexts/SettingsContext', '../../src/contexts/DictationContext', '../../src/components/Logo',
  '../../src/components/Sidebar/RecordingIndicator', '../../src/components/shared/DownloadProgressToast',
  '../../src/contexts/TasksContext',
];
const originals = await Promise.all(paths.map(async (path) => ({ ...await import(path) })));
afterAll(() => { paths.forEach((path, index) => mock.module(path, () => originals[index])); });

let isModelsInSidebar = false;
let section: string | null = null;
const openSettings = mock((_section?: string) => {});
const Nothing = () => null;
const replace = (index: number, parts: object) => mock.module(paths[index], () => ({ ...originals[index], ...parts }));
let pathname = '/';
replace(0, { usePathname: () => pathname });
replace(1, { default: ({ children, ...props }: React.ComponentProps<'a'>) => <a {...props}>{children}</a> });
replace(2, { useConfig: () => ({ isModelsInSidebar }) });
replace(3, { useSettings: () => ({ section, openSettings }) });
let overview: { supported: boolean } | null = null;
replace(4, { useDictation: () => ({ overview }) });
replace(5, { default: Nothing });
replace(6, { RecordingIndicator: Nothing });
let downloads = 0;
replace(7, { DownloadProgressToastProvider: () => {
  useEffect(() => { downloads += 1; }, []);
  return null;
} });
const today = dayOf(new Date());
let tasks: object[] | null = null;
replace(8, { useTasks: () => ({ tasks, today }) });
const { default: Sidebar } = await import('../../src/components/Sidebar');
const { MeetingStageContext } = await import('../../src/contexts/MeetingStageContext');

let view: ReactTestRenderer;
const show = () => act(async () => { view = create(<Sidebar />); });
const buttons = () => view.root.findAllByType('button');
const isActive = (index: number) => String(buttons()[index].props.className).split(' ').includes('bg-raised');
afterEach(async () => { await act(async () => { view.unmount(); }); });

test('the models are in the sidebar only if the user wants them there', async () => {
  await show();
  expect(buttons()).toHaveLength(1);
  await act(async () => { view.unmount(); });

  isModelsInSidebar = true;
  await show();
  await act(async () => { buttons()[0].props.onClick(); });
  expect(openSettings.mock.calls).toEqual([['models']]);
  await act(async () => { view.unmount(); });

  // Only the entry that was clicked is marked
  section = 'models';
  await show();
  expect([isActive(0), isActive(1)]).toEqual([true, false]);
  await act(async () => { view.unmount(); });
  section = 'summary';
  await show();
  expect([isActive(0), isActive(1)]).toEqual([false, true]);
});

test('the tasks and the people come after the meetings on every system, and are marked on their pages', async () => {
  const links = () => view.root.findAllByType('a').map(({ props }) => props.href);
  for (const supported of [true, false]) {
    overview = { supported };
    await show();
    expect(links().slice(links().indexOf('/meetings')).slice(0, 3)).toEqual(['/meetings', '/tasks', '/people']);
    await act(async () => { view.unmount(); });
  }
  // The address of a person has only another query
  for (pathname of ['/tasks', '/people']) {
    await show();
    expect(view.root.findAllByProps({ 'aria-current': 'page' }).filter(({ type }) => type === 'a').map(({ props }) => props.href)).toEqual([pathname]);
    if (pathname === '/tasks') await act(async () => { view.unmount(); });
  }
});

test('the tasks have the number of those that the user has to do by now, and none without them', async () => {
  const count = () => view.root.findAllByProps({ title: 'Due today or before' }).map(({ children }) => children[0]);
  const task = (due_on: string | null, is_user = true, state = 'open') => ({ state, due_on, owner: { name: 'You', is_user, person_id: null } });
  tasks = null;
  await show();
  expect(count()).toEqual([]);
  tasks = [task(today), task('2020-01-01'), task(null), task('2999-01-01'), task(today, false), task(today, true, 'done')];
  await act(async () => { view.update(<Sidebar />); });
  expect(count()).toEqual(['2']);
  tasks = [task(null)];
  await act(async () => { view.update(<Sidebar />); });
  expect(count()).toEqual([]);
});

test('a recording has the whole window, and what the sidebar knows about downloads stays', async () => {
  const draw = (isSidebarHidden: boolean) => (
    <MeetingStageContext.Provider value={{ isSidebarHidden } as any}><Sidebar /></MeetingStageContext.Provider>
  );
  const isShown = () => !String(view.root.findByType('aside').props.className).split(' ').includes('hidden');
  downloads = 0;
  await act(async () => { view = create(draw(false)); });
  expect(isShown()).toBe(true);
  await act(async () => { view.update(draw(true)); });
  expect(isShown()).toBe(false);
  await act(async () => { view.update(draw(false)); });
  expect([isShown(), downloads]).toEqual([true, 1]);
});

test('the logo is the small mark and the name of the app, and opens "About"', async () => {
  const Logo = originals[5].default;
  await act(async () => { view = create(<Logo />); });
  expect(view.root.findAllByType(Mark)).toHaveLength(1);
  const [button] = buttons();
  expect(button.props['aria-label']).toBe('About Tandem');
  expect(button.findByType('span').children).toEqual(['Tandem']);
  await act(async () => { button.props.onClick(); });
  expect(openSettings).toHaveBeenLastCalledWith('about');
});
