import React from 'react';
import { expect, test } from 'bun:test';
import { act, create } from 'react-test-renderer';
import { EmptyStateSummary } from '../../src/components/EmptyStateSummary';
import { Listener } from '../../src/components/Listener';

function show(isClaude: boolean) {
  let view!: ReturnType<typeof create>;
  act(() => { view = create(<EmptyStateSummary onGenerate={() => {}} hasModel isClaude={isClaude} />); });
  return { characters: view.root.findAllByType(Listener).length, button: view.root.findByType('button').props.className };
}

test('the look of Claude appears only when Claude writes the summary', () => {
  const claude = show(true);
  expect(claude.characters).toBe(1);
  expect(claude.button).toContain('bg-clay-600');
  const other = show(false);
  expect(other.characters).toBe(0);
  expect(other.button).not.toContain('clay');
});
