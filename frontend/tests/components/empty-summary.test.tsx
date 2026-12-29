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

test('the page says what the summary would be written from', () => {
  const look = (basis: 'transcript' | 'few words' | 'notes' | 'nothing') => {
    let view!: ReturnType<typeof create>;
    act(() => { view = create(<EmptyStateSummary onGenerate={() => {}} hasModel basis={basis} />); });
    return [JSON.stringify(view.toJSON()), view.root.findAllByType('button').length] as const;
  };
  expect(look('few words')).toEqual([expect.stringContaining('little to summarize'), 1]);
  expect(look('notes')).toEqual([expect.stringContaining('from your notes'), 1]);
  expect(look('nothing')).toEqual([expect.stringContaining('nothing to summarize'), 0]);
});
