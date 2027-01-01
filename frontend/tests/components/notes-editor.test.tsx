import React from 'react';
import { afterAll, afterEach, beforeAll, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const paths = ['@blocknote/shadcn', '../../src/lib/theme'];
const originals = await Promise.all(paths.map(async (path) => ({ ...await import(path) })));
/** What the real editor is shown with */
let shown: any;
mock.module(paths[0], () => ({ ...originals[0], BlockNoteView: (props: any) => { shown = props; return null; } }));
mock.module(paths[1], () => ({ ...originals[1], useTheme: () => 'dark' }));
const { PassTabs } = await import('../../src/components/shared/PassTabs');
const { NotesEditor } = await import('../../src/components/Notes/NotesEditor');

const globals = { document: { createElement: () => ({}), querySelector: () => ({}) }, window: { setTimeout: () => 0 } };
const before = Object.keys(globals).map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const);
beforeAll(() => { for (const [name, value] of Object.entries(globals)) Object.defineProperty(globalThis, name, { configurable: true, writable: true, value }); });
afterAll(() => {
  paths.forEach((path, index) => mock.module(path, () => originals[index]));
  for (const [name, old] of before) if (old) Object.defineProperty(globalThis, name, old); else Reflect.deleteProperty(globalThis, name);
});

let view: ReactTestRenderer;
const onChange = mock((_text: string) => {});
const draw = (props: object = {}) => <NotesEditor text="" placeholder={<i>What was important?</i>} onChange={onChange} {...props} />;
const open = async (props?: object) => {
  onChange.mockClear();
  await act(async () => { view = create(draw(props)); });
};
const isAsked = () => view.root.findAllByType('i').length === 1;
/** As the editor does it: it changes, and then it tells so */
const type = (text: string) => act(async () => {
  const inner = shown.editor._tiptapEditor;
  inner.dispatch(text ? inner.state.tr.insertText(text, 3) : inner.state.tr.delete(3, inner.state.doc.content.size - 3));
  shown.onChange();
});
afterEach(async () => { await act(async () => view.unmount()); });

test('the placeholder is there only as long as the notes are empty', async () => {
  await open();
  expect(isAsked()).toBe(true);
  await type('Ask Anna');
  expect([isAsked(), onChange.mock.calls]).toEqual([false, [['Ask Anna']]]);
  await type('');
  expect([isAsked(), onChange.mock.calls.at(-1)]).toEqual([true, ['']]);
  await act(async () => { view.update(draw({ isReadOnly: true })); });
  expect(isAsked()).toBe(false);
});

test('a change that is none of the text is not told, so what was only looked at is not saved', async () => {
  await open({ text: '1. a\r\n2. b' });
  await act(async () => { shown.onChange(); });
  expect(onChange).not.toHaveBeenCalled();
  await type('x');
  expect(onChange.mock.calls).toEqual([['1. xa\r\n2. b']]);
});

test('notes without a word are no notes', async () => {
  await open({ text: '- a' });
  await type('');
  expect(onChange.mock.calls).toEqual([['']]);
});

test('notes that the meeting gets cannot be changed any more, and the editor stays the same one', async () => {
  await open({ text: 'a' });
  const { editor } = shown;
  const setEditable = mock((_isEditable: boolean) => {});
  Object.defineProperty(editor, 'isEditable', { configurable: true, set: setEditable, get: () => true });
  await act(async () => { view.update(draw({ text: 'a', isReadOnly: true })); });
  expect([setEditable.mock.calls, shown.editor === editor]).toEqual([[[false]], true]);
  // BlockNote would put the editor into the page anew with this, and nobody would hear of the next changes
  expect('editable' in shown).toBe(false);
});

test('nothing opens over the notes: no menu, no list of emojis, no buttons', async () => {
  await open();
  expect(shown).toMatchObject({ sideMenu: false, formattingToolbar: false, linkToolbar: false, slashMenu: false, emojiPicker: false, filePanel: false, tableHandles: false });
});

test('Tab goes on through the page until somebody writes or clicks there, and then where nothing can be indented', async () => {
  let isItem = true;
  await act(async () => { view = create(<PassTabs takesTab={() => isItem}><p /></PassTabs>); });
  const { onKeyDownCapture, onPointerDownCapture, onBlurCapture } = view.root.findByType('div').props;
  /** Whether the editor gets it */
  const press = (key: string, place: string | null = null) => {
    const stopPropagation = mock(() => {});
    onKeyDownCapture({ key, stopPropagation, target: { closest: (wanted: string) => (wanted === place ? {} : null) } });
    return stopPropagation.mock.calls.length === 0;
  };
  expect([press('Tab'), press('Shift'), press('Tab')]).toEqual([false, true, false]);
  // Enter on the time of a line is a click
  expect([press('Enter', '.line-time'), press('Tab')]).toEqual([true, false]);
  expect([press('a'), press('Tab')]).toEqual([true, true]);
  isItem = false;
  expect(press('Tab')).toBe(false);
  isItem = true;
  onBlurCapture();
  expect(press('Tab')).toBe(false);
  onPointerDownCapture({ target: { closest: () => null } });
  expect(press('Tab')).toBe(true);
});
