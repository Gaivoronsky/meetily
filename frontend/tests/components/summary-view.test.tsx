import React, { createRef } from 'react';
import { afterAll, afterEach, beforeAll, beforeEach, expect, jest, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { BlockNoteEditor } from '@blocknote/core';
import { EditorState, TextSelection } from '@tiptap/pm/state';
import type { BlockNoteSummaryViewRef } from '../../src/components/AISummary/BlockNoteSummaryView';
import type { SummaryParts } from '../../src/components/AISummary/summaryParts';

const paths = ['@blocknote/react', '../../src/components/AISummary/SummaryEditor', '../../src/components/AISummary/index'];
const originals = await Promise.all(paths.map(async (path) => ({ ...await import(path) })));
afterAll(() => { paths.forEach((path, index) => mock.module(path, () => originals[index])); });

/** An editor as far as the view knows it. Its text is Markdown, and each change of it has its marks */
let editor: any;
let changes: Array<Record<string, unknown>>;
mock.module(paths[0], () => ({ ...originals[0], useCreateBlockNote: ({ extensions }: any) => { editor.parts = extensions[0]; return editor; } }));
let edit: (text: string) => void;
mock.module(paths[1], () => ({ SummaryEditor: ({ onChange }: any) => {
  edit = (text) => { editor.document = text; onChange(); };
  return <p>the text</p>;
} }));
mock.module(paths[2], () => ({ AISummary: () => <p>the sections</p> }));
const { BlockNoteSummaryView } = await import('../../src/components/AISummary/BlockNoteSummaryView');
const { SummaryParts: Parts } = await import('../../src/components/AISummary/summaryParts');

const names = ['document', 'ResizeObserver'];
const before = names.map((name) => Object.getOwnPropertyDescriptor(globalThis, name));
const box = (top: number) => ({ getBoundingClientRect: () => ({ top }) });
/** Where the editor leaves room for the tasks */
let place: any;
/** The tasks, which stand over it */
let tasks: any;
beforeAll(() => {
  Object.defineProperty(globalThis, 'document', { configurable: true, value: {
    createElement: () => ({ style: {}, isConnected: false, ...box(0), addEventListener(name: string, handler: () => void) { this[`on${name}`] = handler; } } as any),
  } });
  Object.defineProperty(globalThis, 'ResizeObserver', { configurable: true, value: class { observe() {} disconnect() {} } });
});
afterAll(() => {
  names.forEach((name, index) => { if (before[index]) Object.defineProperty(globalThis, name, before[index]!); else Reflect.deleteProperty(globalThis, name); });
});

let view: ReactTestRenderer | undefined;
beforeEach(() => {
  jest.useFakeTimers();
  changes = [];
  tasks = { style: {}, offsetHeight: 214, parentElement: box(100) };
  editor = {
    document: '',
    tryParseMarkdownToBlocks: async (markdown: string) => `read: ${markdown}`,
    replaceBlocks: (_old: unknown, blocks: string) => { editor.document = blocks; },
    transact: (work: (change: any) => void) => {
      const marks = {};
      work({ setMeta: (name: string, value: unknown) => Object.assign(marks, { [name]: value }) });
      changes.push(marks);
    },
    blocksToMarkdownLossy: async (blocks: string) => `written: ${blocks}`,
  };
});
afterEach(async () => {
  await act(async () => view?.unmount());
  view = undefined;
  jest.useRealTimers();
});

async function open(summary: object, props: object = {}) {
  const ref = createRef<BlockNoteSummaryViewRef>();
  const [onSave, onDirtyChange] = [mock(async (_summary: any) => {}), mock((_isDirty: boolean) => {})];
  await act(async () => {
    view = create(<BlockNoteSummaryView ref={ref} summaryData={summary} onSave={onSave} onDirtyChange={onDirtyChange} tasks={<i>tasks</i>} {...props} />, { createNodeMock: () => tasks });
  });
  await act(async () => { jest.advanceTimersByTime(200); });
  place = editor.parts.place;
  return { ref: ref.current!, now: () => ref.current!, onSave, onDirtyChange };
}

const SUMMARY = 'The launch stays on 5 April.\n\n- The price stays [04:06]\n- The bank is late [75:12]\n';

test('a summary that was only looked at is not changed, and is copied as it was written', async () => {
  const { ref, onSave, onDirtyChange } = await open({ markdown: SUMMARY });
  expect([ref.isDirty, await ref.getMarkdown()]).toEqual([false, SUMMARY]);
  await ref.saveSummary();
  expect([onSave.mock.calls, onDirtyChange.mock.calls]).toEqual([[], [[false]]]);
  // Otherwise Undo would end at an empty one
  expect(changes).toEqual([{ addToHistory: false }]);
});

test('a change by hand is saved with its blocks, and is in the next copy', async () => {
  const { now, onSave } = await open({ markdown: SUMMARY });
  await act(async () => edit('changed'));
  expect([now().isDirty, await now().getMarkdown()]).toEqual([true, 'written: changed']);
  await act(async () => now().saveSummary());
  expect([onSave.mock.calls, now().isDirty]).toEqual([[[{ markdown: 'written: changed', summary_json: 'changed' }]], false]);
  // The page still has the summary from before the change
  expect(await now().getMarkdown()).toBe('written: changed');
});

test('a summary that was changed before is shown from its blocks', async () => {
  const { now, onSave } = await open({ markdown: 'old', summary_json: [{ type: 'paragraph' }] });
  expect([now().isDirty, changes]).toEqual([false, []]);
  await act(async () => edit('again'));
  await act(async () => now().saveSummary());
  expect(onSave.mock.calls[0][0].summary_json).toBe('again');
});

test('the tasks are over their place, also when the text before it changes', async () => {
  await open({ markdown: SUMMARY });
  // The editor is not in the page yet
  expect(tasks.style.visibility).toBe('hidden');
  Object.assign(place, { isConnected: true }, box(180));
  editor.parts.onDrawn();
  expect([tasks.style, place.style]).toEqual([{ visibility: '', top: '80px' }, { height: '214px' }]);
  Object.assign(place, box(200));
  editor.parts.onDrawn();
  expect(tasks.style.top).toBe('100px');
});

test('a summary with sections of an old version has the tasks above it', async () => {
  await open({ MeetingName: 'Weekly', _section_order: [], points: { title: 'Points', blocks: [] } });
  expect(JSON.stringify(view!.toJSON())).toMatch(/tasks.*the sections/);
});

// What is drawn over the text

const { pmSchema } = BlockNoteEditor.create({ _headless: true });
const block = (type: string, text: string, ...below: any[]) => (
  pmSchema.node('blockContainer', { id: text }, [pmSchema.node(type, null, text ? [pmSchema.text(text)] : []), ...below.length > 0 ? [pmSchema.node('blockGroup', null, below)] : []])
);
const withLabel = (label: string, text: string) => (
  pmSchema.node('blockContainer', { id: label }, [pmSchema.node('paragraph', null, [pmSchema.text(label, [pmSchema.mark('bold')]), pmSchema.text(text)])])
);
const table = (text: string) => pmSchema.node('blockContainer', { id: 't' }, [
  pmSchema.node('table', null, [pmSchema.node('tableRow', null, [pmSchema.node('tableCell', null, [pmSchema.node('tableParagraph', null, [pmSchema.text(text)])])])]),
]);
/** Where the tasks are, which texts are hidden, and what the buttons say. With the cursor in a text, if there is one */
function drawn(blocks: any[], cursor?: string) {
  const parts: SummaryParts = new Parts();
  const doc = pmSchema.node('doc', null, [pmSchema.node('blockGroup', null, blocks)]);
  let state = EditorState.create({ doc, plugins: parts.plugins });
  doc.descendants((node, pos) => { if (cursor && node.text === cursor) state = state.apply(state.tr.setSelection(TextSelection.create(doc, pos + 1))); });
  const all = (parts.plugins[0].props.decorations as any).call(parts.plugins[0], state).find();
  const buttons = all.filter((one: any) => one.spec.key?.startsWith('time')).map((one: any) => one.type.toDOM());
  return {
    parts, buttons,
    before: doc.resolve(all.find((one: any) => one.spec.key === 'tasks').from).nodeBefore?.textContent ?? null,
    hidden: all.filter(({ from, to }: any) => from < to).map(({ from, to, type }: any) => [doc.textBetween(from, to), type.attrs.class]),
    times: buttons.map((button: any) => button.textContent),
  };
}

test('the tasks come after the first paragraph, and without one before everything', () => {
  const bullet = block('bulletListItem', 'The price stays');
  expect(drawn([block('paragraph', 'The launch stays.'), bullet]).before).toBe('The launch stays.');
  expect([drawn([bullet]).before, drawn([block('heading', 'Decisions'), bullet]).before, drawn([block('paragraph', '')]).before]).toEqual([null, null, '']);
});

test('a letter is not parted by the tasks', () => {
  const before = (label: string, text: string) => drawn([withLabel(label, text), block('paragraph', 'Hi everybody,')]).before;
  expect([before('Subject:', ' Launch on 5 April'), before('Тема: ', 'Запуск'), before('Subject', ': Launch')]).toEqual([null, null, null]);
  expect(before('Anna', ' has won.')).toBe('Anna has won.');
});

test('a time that somebody has typed outside of a list stays as it is', () => {
  const { hidden, times } = drawn([block('paragraph', 'The call starts at [14:30]'), block('heading', 'Final score [21:15]'), block('numberedListItem', 'One [04:06]'), block('checkListItem', 'Two [04:53]')]);
  expect([hidden.map(([text]: string[]) => text), times]).toEqual([[' [04:06]', ' [04:53]'], ['04:06', '04:53']]);
});

test('Enter at the end of the words of a fact leaves its time there', () => {
  const doc = pmSchema.node('doc', null, [pmSchema.node('blockGroup', null, [block('bulletListItem', 'The price stays [04:06]'), block('paragraph', 'At [14:30]')])]);
  const { handleKeyDown } = new Parts().plugins[0].props as any;
  /** Where the editor makes a new item, if Enter is pressed in a text after so many letters */
  const split = (text: string, from: number, to = from, more = {}) => {
    let start = 0;
    doc.descendants((node, pos) => { if (node.isText && node.text === text) start = pos; });
    const view = { state: EditorState.create({ doc, selection: TextSelection.create(doc, start + from, start + to) }), dispatch(change: any) { view.state = view.state.apply(change); } };
    // The editor still has to do it
    expect(handleKeyDown(view, { key: 'Enter', ...more })).toBe(false);
    return view.state.selection.to - start;
  };
  const [fact, whole, words] = ['The price stays [04:06]', 'The price stays [04:06]'.length, 'The price stays'.length];
  expect([split(fact, words), split(fact, words + 1), split(fact, whole)]).toEqual([whole, whole, whole]);
  // In the middle of the words it parts them, and the rest is as always
  expect([split(fact, 3), split(fact, 3, words), split(fact, words, words, { shiftKey: true }), split(fact, words, words, { key: 'a' }), split('At [14:30]', 2)]).toEqual([3, words, words, words, 2]);
});

test('the buttons over selected text fit into a narrow panel', () => {
  const keys = (originals[1].TextToolbar({}).props.children as React.ReactElement[]).map(({ key }) => String(key));
  expect(keys.filter((key) => /align|color/i.test(key))).toEqual([]);
  expect(keys).toEqual(expect.arrayContaining(['blockTypeSelect', 'boldStyleButton', 'createLinkButton']));
});

test('a time at the end of a text is a button that leads there, and a cell of a table keeps its text', () => {
  const { parts, hidden, times, buttons } = drawn([
    block('paragraph', 'At 10:30.'), block('bulletListItem', 'The price stays [04:06]', block('bulletListItem', 'Below it [75:12]')), table('Call [01:02]'),
  ]);
  expect(hidden).toEqual([[' [04:06]', 'summary-time-text'], [' [75:12]', 'summary-time-text']]);
  expect(times).toEqual(['04:06', '1:15:12']);
  const show = mock((_second: number) => {});
  parts.onShowTime = show;
  buttons[1].onclick();
  expect(show.mock.calls).toEqual([[4512]]);
});

test('a time is seen as text where somebody writes, so that it can be deleted', () => {
  const blocks = [block('bulletListItem', 'One [04:06]'), block('bulletListItem', 'Two [04:53]')];
  expect(drawn(blocks, 'Two [04:53]').hidden.map(([, name]: string[]) => name)).toEqual(['summary-time-text', 'summary-time-text is-written-in']);
});
