import React from 'react';
import { afterAll, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const paths = ['@blocknote/react', '@blocknote/shadcn', '../../src/lib/theme'];
const originals = await Promise.all(paths.map(async (path) => ({ ...await import(path) })));
afterAll(() => { paths.forEach((path, index) => mock.module(path, () => originals[index])); });
/** What the editor is told about the things around its text */
let options: Record<string, unknown>;
mock.module(paths[0], () => ({
  ...originals[0], SideMenuController: () => <i data-over="block" />, FormattingToolbarController: () => <i data-over="selection" />,
}));
mock.module(paths[1], () => ({ ...originals[1], BlockNoteView: ({ children, ...props }: any) => { options = props; return children ?? null; } }));
mock.module(paths[2], () => ({ ...originals[2], useTheme: () => 'dark' }));
const { SummaryEditor } = await import('../../src/components/AISummary/SummaryEditor');

test('there is nothing beside a block, and buttons over selected text only if it can be changed', () => {
  let view!: ReactTestRenderer;
  const over = (editable: boolean) => {
    act(() => {
      const element = <SummaryEditor editor={{} as any} editable={editable} onChange={() => {}} />;
      if (view) view.update(element); else view = create(element);
    });
    // Those that BlockNote brings by itself are off
    expect(options).toMatchObject({ editable, sideMenu: false, formattingToolbar: false });
    return view.root.findAllByType('i').map(({ props }) => props['data-over']);
  };
  expect([over(true), over(false), over(true)]).toEqual([['selection'], [], ['selection']]);
});
