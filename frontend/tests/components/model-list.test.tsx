import React from 'react';
import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import type { ModelStatus } from '../../src/lib/whisper';

// The real dialog needs a browser to open
const modalPath = '../../src/components/ConfirmationModel/confirmation-modal';
const originalModal = { ...await import(modalPath) };
afterAll(() => { mock.module(modalPath, () => originalModal); });
mock.module(modalPath, () => ({
  ConfirmationModal: ({ isOpen, onConfirm }: { isOpen: boolean; onConfirm: () => void }) =>
    isOpen ? <button aria-label="confirm" onClick={onConfirm} /> : null,
}));
const { ModelList, ModelRow } = await import('../../src/components/ModelList');

const on = { select: mock(() => {}), download: mock(() => {}), cancel: mock(() => {}), remove: mock(() => {}) };
beforeEach(() => { Object.values(on).forEach((handler) => handler.mockClear()); });

function show(status: ModelStatus, props: Partial<React.ComponentProps<typeof ModelRow>> = {}) {
  let view!: ReactTestRenderer;
  act(() => {
    view = create(
      <ModelRow name="Small" about="Good for notes" size={466} status={status} isSelected={false}
        onSelect={on.select} onDownload={on.download} onCancel={on.cancel} onDelete={on.remove} {...props} />,
    );
  });
  return view;
}
const labels = (view: ReactTestRenderer) =>
  view.root.findAllByType('button').map((button) => button.props['aria-label']);
const click = (view: ReactTestRenderer, label: string) =>
  act(() => view.root.findAllByType('button').find((button) => button.props['aria-label'] === label)!.props.onClick());
const text = (view: ReactTestRenderer) => JSON.stringify(view.toJSON());

test('offers what can be done in each state', () => {
  expect(labels(show('Missing'))).toEqual(['Download Small']);
  expect(labels(show('Available'))).toEqual(['Delete Small', 'Use Small']);
  expect(labels(show('Available', { onDelete: undefined }))).toEqual(['Use Small']);
  expect(labels(show({ Error: 'No network' }))).toEqual(['Retry Small']);
  expect(labels(show({ Corrupted: { file_size: 1, expected_min_size: 2 } }))).toEqual(['Delete Small', 'Repair Small']);
  expect(labels(show({ Downloading: { progress: 42 } }))).toEqual(['Cancel download of Small']);
});

test('the chosen model is marked and cannot be chosen again', () => {
  const inUse = show('Available', { isSelected: true });
  expect(labels(inUse)).toEqual(['Delete Small']);
  expect(text(inUse)).toContain('In use');
  expect(text(show('Available', { isSelected: true, isDraft: true }))).toContain('Selected');
});

test('shows progress, and a cancelled download cannot be cancelled twice', () => {
  const view = show({ Downloading: { progress: 41.6 } });
  expect(view.root.findByProps({ role: 'progressbar' }).props['aria-valuenow']).toBe(42);
  expect(text(view)).toContain('42% · 196 MB of 466 MB');
  const cancelling = show({ Downloading: { progress: 41.6 } }, { isCancelling: true });
  expect(text(cancelling)).toContain('Cancelling…');
  expect(cancelling.root.findByType('button').props.disabled).toBe(true);
});

test('a good model is deleted only after a confirmation, a damaged one at once', () => {
  const view = show('Available');
  click(view, 'Delete Small');
  expect(on.remove).not.toHaveBeenCalled();
  click(view, 'confirm');
  expect(on.remove).toHaveBeenCalledTimes(1);
  expect(labels(view)).not.toContain('confirm');

  click(show({ Corrupted: { file_size: 1, expected_min_size: 2 } }), 'Delete Small');
  expect(on.remove).toHaveBeenCalledTimes(2);
});

test('a list shows its own loading, error and empty state', () => {
  const list = (props: Partial<React.ComponentProps<typeof ModelList>>) => {
    let view!: ReactTestRenderer;
    act(() => { view = create(<ModelList title="Models" empty="Nothing here" {...props}>{[]}{false}</ModelList>); });
    return view;
  };
  expect(text(list({}))).toContain('Nothing here');
  expect(text(list({ isLoading: true }))).toContain('Loading models...');
  const onRetry = mock(() => {});
  const failed = list({ error: 'Engine not initialized', onRetry });
  expect(text(failed)).toContain('Engine not initialized');
  act(() => failed.root.findByType('button').props.onClick());
  expect(onRetry).toHaveBeenCalledTimes(1);
});
