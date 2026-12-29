import React from 'react';
import { afterAll, afterEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const paths = [
  'next/navigation', 'next/link', '../../src/contexts/ConfigContext', '../../src/contexts/SettingsContext', '../../src/contexts/DictationContext', '../../src/components/Logo',
  '../../src/components/Sidebar/RecordingIndicator', '../../src/components/Sidebar/SidebarProvider', '../../src/components/shared/DownloadProgressToast',
];
const originals = await Promise.all(paths.map(async (path) => ({ ...await import(path) })));
afterAll(() => { paths.forEach((path, index) => mock.module(path, () => originals[index])); });

let isModelsInSidebar = false;
let section: string | null = null;
const openSettings = mock((_section?: string) => {});
const Nothing = () => null;
const replace = (index: number, parts: object) => mock.module(paths[index], () => ({ ...originals[index], ...parts }));
replace(0, { usePathname: () => '/' });
replace(1, { default: ({ children }: { children: React.ReactNode }) => <a>{children}</a> });
replace(2, { useConfig: () => ({ isModelsInSidebar }) });
replace(3, { useSettings: () => ({ section, openSettings }) });
replace(4, { useDictation: () => ({ overview: null }) });
replace(5, { default: Nothing });
replace(6, { RecordingIndicator: Nothing });
replace(7, { useSidebar: () => ({ doodlePath: null, doodleDate: null }) });
replace(8, { DownloadProgressToastProvider: Nothing });
const { default: Sidebar } = await import('../../src/components/Sidebar');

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
