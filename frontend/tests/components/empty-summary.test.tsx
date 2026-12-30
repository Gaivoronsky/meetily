import React from 'react';
import { expect, test } from 'bun:test';
import { act, create } from 'react-test-renderer';
import { EmptyStateSummary } from '../../src/components/EmptyStateSummary';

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
