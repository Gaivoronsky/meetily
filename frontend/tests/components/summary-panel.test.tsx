import React from 'react';
import { afterAll, describe, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const paths = ['../../src/components/AISummary/BlockNoteSummaryView', '../../src/contexts/SettingsContext'];
const originals = await Promise.all(paths.map(async (path) => ({ ...await import(path) })));
afterAll(() => { paths.forEach((path, index) => mock.module(path, () => originals[index])); });
const openSettings = mock((_section: string) => {});
mock.module(paths[0], () => ({ ...originals[0], BlockNoteSummaryView: () => null }));
mock.module(paths[1], () => ({ ...originals[1], useSettings: () => ({ openSettings }) }));
const { SummaryPanel } = await import('../../src/components/MeetingDetails/SummaryPanel');

const [rewrite, tryAgain] = [mock(() => {}), mock(() => {})];
let view: ReactTestRenderer;
const show = (props: Record<string, unknown>) => {
  act(() => {
    view = create(<SummaryPanel {...{
      summary: { markdown: 'First part' }, hasSummary: true, isFirstPartOnly: true, isDirty: false, hasModel: true, error: null, isModelLoading: false,
      isGenerating: false, onRewrite: rewrite, onTryAgain: tryAgain, ...props,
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

describe('without a summary', () => {
  const NONE = { summary: null, hasSummary: false, isFirstPartOnly: false };
  const buttons = () => view.root.findAllByType('button').map(({ props: { children } }) => children);
  const press = (name: string) => act(() => { view.root.findAllByType('button').find(({ props: { children } }) => children === name)!.props.onClick(); });

  test('the panel has the reason, and a way to try again or to take another model', () => {
    show({ ...NONE, error: 'No connection' });
    expect(view.root.findByProps({ role: 'alert' }).children.join('')).toBe('Could not write the summary. No connection');
    expect(buttons()).toEqual(['Try again', 'Choose another model']);
    press('Try again');
    expect(tryAgain).toHaveBeenCalledTimes(1);
    press('Choose another model');
    expect(openSettings.mock.calls).toEqual([['summary']]);
  });

  test('the panel leads to the settings if no model is chosen, and there is nothing to try again', () => {
    for (const error of [null, 'No connection']) {
      show({ ...NONE, error, hasModel: false });
      expect(JSON.stringify(view.toJSON())).toContain(error ?? 'No model is chosen for summaries.');
      expect(buttons()).toEqual(['Choose a model']);
    }
  });

  test('the panel says that one is being written, and is empty otherwise', () => {
    show({ ...NONE, isGenerating: true, isClaude: true, error: 'No connection' });
    expect(view.root.findByProps({ role: 'status' }).children.at(-1)).toBe('Claude is writing the summary...');
    expect(buttons()).toEqual([]);
    show(NONE);
    expect(view.toJSON()).toBeNull();
  });
});
