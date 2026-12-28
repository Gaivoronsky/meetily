import React from 'react';
import { afterAll, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

// The real menu needs a browser to open
const originalMenu = { ...await import('../../src/components/ui/dropdown-menu') };
afterAll(() => { mock.module('../../src/components/ui/dropdown-menu', () => originalMenu); });
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;
mock.module('../../src/components/ui/dropdown-menu', () => ({
  ...originalMenu,
  DropdownMenu: Pass, DropdownMenuTrigger: Pass, DropdownMenuContent: Pass, DropdownMenuLabel: Pass,
  DropdownMenuSeparator: () => null,
  DropdownMenuItem: ({ children, onClick }: { children?: React.ReactNode; onClick: () => void }) =>
    <li onClick={onClick}>{children}</li>,
}));
const { SummaryModelMenu } = await import('../../src/components/MeetingDetails/SummaryModelMenu');

const onChange = mock((_model: string | null) => {});
const onOpenSettings = mock(() => {});
function show(provider: 'claude-code' | 'builtin-ai', model: string, claudeModel: string | null) {
  let view!: ReactTestRenderer;
  act(() => {
    view = create(<SummaryModelMenu defaultConfig={{ provider, model, whisperModel: 'base' }} claudeModel={claudeModel}
      onClaudeModelChange={onChange} onOpenSettings={onOpenSettings} />);
  });
  const items = view.root.findAllByType('li');
  return { view, items, labels: items.map((item) => item.findAllByType('span')[0]?.props.children) };
}

test('offers the default first and does not repeat it', () => {
  expect(show('claude-code', 'opus', null).labels.slice(0, 4))
    .toEqual(['Claude Opus (default)', 'Claude Sonnet', 'Claude Haiku', 'Claude Fable']);
  expect(show('builtin-ai', 'qwen3.5:4b', null).labels.slice(0, 2)).toEqual(['qwen3.5:4b (default)', 'Claude Opus']);
});

test('a choice is shown on the button and can be taken back', () => {
  const { view, items } = show('claude-code', 'opus', 'haiku');
  expect(JSON.stringify(view.root.findByType('button').findAllByType('span')[0].props.children)).toContain('Claude Haiku');
  items[1].props.onClick();
  expect(onChange).toHaveBeenLastCalledWith('sonnet');
  items[0].props.onClick();
  expect(onChange).toHaveBeenLastCalledWith(null);
  items.at(-1)!.props.onClick();
  expect(onOpenSettings).toHaveBeenCalledTimes(1);
});
