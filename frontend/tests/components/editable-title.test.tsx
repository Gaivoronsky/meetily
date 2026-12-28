import React from 'react';
import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { EditableTitle } from '../../src/components/EditableTitle';

// The test environment has no page
const originalDocument = globalThis.document;
const pressOutside = new Set<(event: { target: unknown }) => void>();
Object.assign(globalThis, { document: {
  addEventListener: (_type: string, listener: any) => pressOutside.add(listener),
  removeEventListener: (_type: string, listener: any) => pressOutside.delete(listener),
} });
afterAll(() => { Object.assign(globalThis, { document: originalDocument }); });

let view: ReactTestRenderer;
const onSave = mock(async (_title: string) => {});
/** Without it the same key press clicks the button that replaces the field */
const preventDefault = mock(() => {});
const input = () => view.root.findByType('input');
const isEditing = () => view.root.findAllByType('input').length === 1;
const type = (value: string) => act(async () => { input().props.onChange({ target: { value } }); });
/** Enter saves by leaving the field, as the browser does it */
const press = (key: string, isComposing = false) => act(async () => {
  const field = input().props;
  field.onKeyDown({
    key, preventDefault, nativeEvent: { isComposing }, currentTarget: { blur: () => { void field.onBlur(); } },
  });
});
beforeEach(async () => {
  preventDefault.mockClear();
  onSave.mockReset();
  onSave.mockImplementation(async () => {});
  await act(async () => { view = create(<EditableTitle title="Planning" onSave={onSave} label="Meeting title" />); });
  await act(async () => { view.root.findByType('button').props.onClick(); });
});

test('Enter saves a changed title once', async () => {
  await type('  Weekly sync ');
  await press('Enter', true);
  expect(onSave).not.toHaveBeenCalled();
  await press('Enter');
  expect(onSave.mock.calls).toEqual([['Weekly sync']]);
  expect(isEditing()).toBe(false);
  expect(preventDefault).toHaveBeenCalledTimes(1);
});

test('Escape and an unchanged title save nothing', async () => {
  await type('Weekly sync');
  await press('Escape');
  expect(isEditing()).toBe(false);
  await act(async () => { view.root.findByType('button').props.onClick(); });
  expect(input().props.value).toBe('Planning');
  await press('Enter');
  expect(isEditing()).toBe(false);
  expect(onSave).not.toHaveBeenCalled();
});

test('an empty title is refused, and leaving the field brings the old one back', async () => {
  await type('  ');
  await press('Enter');
  expect(isEditing()).toBe(true);
  await act(async () => { await input().props.onBlur(); });
  expect(isEditing()).toBe(false);
  expect(onSave).not.toHaveBeenCalled();
});

test('a title that could not be saved stays in the field', async () => {
  onSave.mockImplementation(async () => { throw new Error('Database is locked'); });
  await type('Weekly sync');
  await press('Enter');
  expect(input().props.value).toBe('Weekly sync');
});

test('a press on a part that moves the window finishes the title too', async () => {
  const blur = mock(() => {});
  await act(async () => {
    view = create(<EditableTitle title="Planning" onSave={onSave} label="Meeting title" />, {
      createNodeMock: ({ type }) => ({ type, blur, focus() {} }),
    });
  });
  pressOutside.clear();
  await act(async () => { view.root.findByType('button').props.onClick(); });
  expect(pressOutside.size).toBe(1);
  pressOutside.forEach((listener) => listener({ target: 'header' }));
  expect(blur).toHaveBeenCalledTimes(1);
  await press('Escape');
  expect(pressOutside.size).toBe(0);
});
