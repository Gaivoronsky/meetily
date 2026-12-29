import React from 'react';
import { afterAll, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const path = '../../src/components/AISummary/BlockNoteSummaryView';
const original = { ...await import(path) };
afterAll(() => { mock.module(path, () => original); });
mock.module(path, () => ({ ...original, BlockNoteSummaryView: () => null }));
const { SummaryPanel } = await import('../../src/components/MeetingDetails/SummaryPanel');

const rewrite = mock(() => {});
const show = (props: Record<string, unknown>) => {
  let view!: ReactTestRenderer;
  act(() => {
    view = create(<SummaryPanel {...{
      summary: { markdown: 'First part' }, hasSummary: true, isFirstPartOnly: true, isDirty: false, basis: 'transcript', hasModel: true, isModelLoading: false,
      isGenerating: false, onRewrite: rewrite, ...props,
    } as any} />);
  });
  return view.root.findAllByType('button').find(({ props: { children } }) => children === 'Write it again');
};

test('a summary of the first part says so and can be written again', () => {
  const button = show({});
  act(() => button!.props.onClick());
  expect(rewrite).toHaveBeenCalledTimes(1);
  expect(show({ isDirty: true })!.props).toMatchObject({ disabled: true, title: 'Save your changes first' });
  expect(show({ isGenerating: true })).toBeUndefined();
  expect(show({ isFirstPartOnly: false })).toBeUndefined();
});
