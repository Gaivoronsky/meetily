import { afterAll, beforeAll, beforeEach, expect, mock, test } from 'bun:test';
import { TextSelection, type EditorState, type Transaction } from '@tiptap/pm/state';
import { NoteLines } from '../../src/components/Notes/noteLines';

/** As much of an element as the editor and the view of a line use */
const element = (tag: string) => ({
  tag, className: '', textContent: '', dataset: {} as Record<string, string>, children: [] as any[], handlers: {} as Record<string, (event: unknown) => void>,
  append(...children: unknown[]) { this.children.push(...children); },
  appendChild(child: unknown) { this.children.push(child); },
  insertBefore(child: unknown) { this.children.unshift(child); },
  removeChild(child: unknown) { this.children = this.children.filter((one) => one !== child); },
  setAttribute() {},
  querySelector(wanted: string): any { return this.children.map((child) => (child.tag === wanted ? child : child.querySelector(wanted))).find(Boolean); },
  replaceChildren(...children: unknown[]) { this.children = children; },
  contains(other: unknown): boolean { return other === this || this.children.some((child) => child.contains(other)); },
  addEventListener(name: string, handler: () => void) { this.handlers[name] = handler; },
});
const globals = { document: { createElement: element, querySelector: () => ({}) }, window: { setTimeout: () => 0 } };
const before = Object.keys(globals).map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const);
beforeAll(() => { for (const [name, value] of Object.entries(globals)) Object.defineProperty(globalThis, name, { configurable: true, writable: true, value }); });
afterAll(() => { for (const [name, old] of before) if (old) Object.defineProperty(globalThis, name, old); else Reflect.deleteProperty(globalThis, name); });

/** The second of the recording, or null if there is none */
let second: number | null;
beforeEach(() => { second = null; });

/** The real editor. Only what draws it is missing, because there is no page here */
function open(text: string) {
  const notes = new NoteLines(text, 'Your notes');
  notes.now = () => second;
  const inner = notes.editor._tiptapEditor as any;
  inner.forceEnablePlugins();
  let state: EditorState = inner.state;
  const view: any = {
    get state() { return state; }, updateState(next: EditorState) { state = next; }, dispatch: (tr: Transaction) => inner.dispatch(tr), editable: true, composing: false,
    posAtDOM: (_: unknown, offset: number) => offset,
  };
  view.someProp = (prop: string, use: (value: any) => unknown) => state.plugins.some((plugin) => {
    const value = (plugin.props as any)[prop];
    return value && use(typeof value === 'function' ? value.bind(plugin) : value);
  });
  inner.view = view;
  const ask = (prop: string, ...args: unknown[]) => state.plugins.some((plugin) => (plugin.props as any)[prop]?.call(plugin, view, ...args));
  const tell = (event: { type: string; [more: string]: unknown }) => state.plugins.some((plugin) => (plugin.props.handleDOMEvents as any)?.[event.type]?.call(plugin, view, event));
  /** Where a text begins, or the position after so many letters of it */
  const at = (words: string, offset = 0) => {
    let found = -1;
    state.doc.descendants((node, pos) => { if (found < 0 && node.isTextblock && node.textContent.startsWith(words)) found = pos + 1; });
    return found + offset;
  };
  const select = (from: number, to = from) => view.dispatch(state.tr.setSelection(TextSelection.create(state.doc, from, to)));
  const clipboard = (type: string, data = '') => {
    const event = { type, preventDefault: mock(() => {}), clipboardData: { getData: () => data, setData: (_: string, text: string) => { data = text; } } };
    tell(event);
    return data;
  };
  /** Whether the editor does it itself, and the page does not */
  const isTaken = (event: { type: string; [more: string]: unknown }) => {
    const preventDefault = mock(() => {});
    tell({ ...event, preventDefault });
    return preventDefault.mock.calls.length === 1;
  };
  return {
    notes, view, at, select, ask, tell,
    text: () => notes.text(),
    /** What the system puts in without a key for the editor */
    input: (inputType: string, data: string | null = null, cancelable = true) => isTaken({ type: 'beforeinput', inputType, data, cancelable }),
    /** In place of the letters between two positions, as a correction */
    replace: (startOffset: number, endOffset: number, text: string) => isTaken({
      type: 'beforeinput', inputType: 'insertReplacementText', data: null, cancelable: true, dataTransfer: { getData: () => text }, getTargetRanges: () => [{ startOffset, endOffset }],
    }),
    isTaken,
    type: (words: string) => {
      for (const letter of words) {
        const { from, to } = state.selection;
        if (!ask('handleTextInput', from, to, letter)) view.dispatch(state.tr.insertText(letter, from, to));
      }
    },
    key: (name: string, keyCode: number, more = {}) => ask('handleKeyDown', { key: name, keyCode, ...more }),
    enter: (more = {}) => ask('handleKeyDown', { key: 'Enter', keyCode: 13, ...more }),
    undo: () => notes.editor.undo(), redo: () => notes.editor.redo(),
    copy: () => clipboard('copy'), cut: () => clipboard('cut'), paste: (data: string) => { clipboard('paste', data); },
  };
}

test('typing makes items, headings and boxes at the beginning of a line, and nothing else', () => {
  const typed = (words: string) => {
    const { type, text } = open('');
    type(words);
    return text();
  };
  expect(['- a', '1. a', '3. a', '# a', '### a', '[] a', '[ ] a', '[x] a'].map(typed)).toEqual(['- a', '1. a', '3. a', '# a', '### a', '- [ ] a', '- [ ] a', '- [x] a']);
  const same = ['+ a', '* a', '#a', '#### a', '-5 a', 'a - b', 'see [] b', '**a** _b_ `c`', '> a', '--- ', '``` ', 'https://a.example b', '/h :smile: ', '2027. a'];
  expect(same.map(typed)).toEqual(same);
  expect(['- [] a', '- - a', '1. 1. a', '# - a'].map(typed)).toEqual(['- [ ] a', '- a', '1. a', '# - a']);
});

test('a number that does not go on from the one above stays what somebody has typed or pasted', () => {
  const { type, text, at, select, paste, enter } = open('1. Intro\n');
  select(at('Intro', 5) + 4);
  type('7. Budget');
  expect(text()).toBe('1. Intro\n7. Budget');
  const fits = open('1. Intro\n');
  fits.select(fits.at('Intro', 5) + 4);
  fits.type('2. Budget');
  fits.enter();
  fits.type('Room');
  expect(fits.text()).toBe('1. Intro\n2. Budget\n3. Room');
  enter();
  paste('7. Budget\n8. Room\n9. Hall\n  1. Chairs');
  expect(text()).toBe('1. Intro\n7. Budget\n7. Budget\n8. Room\n9. Hall\n  1. Chairs');
  // Also if the first number comes into a line that is there
  select(at('Intro', 5));
  paste(' 4. a\n5. b');
  expect(text()).toStartWith('1. Intro 4. a\n5. b\n7. Budget');
  // An item that is there is no text, also if the lines above it go at the same time
  const over = open('1. a\n- b\n1. c');
  over.select(over.at('b'), over.at('c'));
  over.paste('\nd');
  expect(over.text()).toBe('1. a\n2. \ndc');
});

test('there is nothing bold, no color, no link, no picture and no table', () => {
  const { marks, nodes } = open('').notes.editor.pmSchema;
  // The three are in every editor of BlockNote, for changes that somebody suggests
  expect(Object.keys(marks).sort()).toEqual(['deletion', 'insertion', 'modification']);
  expect(Object.values(nodes).filter(({ spec }) => spec.group === 'blockContent').map(({ name }) => name).sort()).toEqual([
    'bulletListItem', 'checkListItem', 'heading', 'numberedListItem', 'paragraph',
  ]);
});

test('whoever types the mark of each line by habit does not get it twice', () => {
  for (const [marks, expected] of [[['- ', '- '], '- One\n- Two'], [['1. ', '2. '], '1. One\n2. Two'], [['[] ', '[] '], '- [ ] One\n- [ ] Two']] as const) {
    const { type, enter, text } = open('');
    type(marks[0]);
    type('One');
    enter();
    type(marks[1]);
    type('Two');
    expect(text()).toBe(expected);
  }
});

test('a mark can be taken back with Backspace, also while something is recorded', () => {
  const { type, key, view } = open('');
  second = 5;
  type('- ');
  expect(view.state.selection.$from.parent.type.name).toBe('bulletListItem');
  key('Backspace', 8);
  const { type: kind, textContent } = view.state.selection.$from.parent;
  expect([kind.name, textContent]).toEqual(['paragraph', '- ']);
});

test('a line keeps its time when it becomes an item, a title or a box later', () => {
  for (const now of [null, 600]) {
    for (const [mark, expected] of [['- ', '- Budget [05:12]'], ['1. ', '1. Budget [05:12]'], ['[] ', '- [ ] Budget [05:12]']]) {
      const { type, text, at, select, undo } = open('Budget [05:12]\nEnd');
      second = now;
      select(at('Budget'));
      type(mark);
      expect(text()).toBe(`${expected}\nEnd`);
      undo();
      expect(text()).toBe('Budget [05:12]\nEnd');
    }
  }
});

test('a line gets the second of its first character, and only while something is recorded', () => {
  const { type, enter, text } = open('');
  second = 246;
  type('- ');
  second = 247;
  type('Price');
  second = 290;
  type(' 14 900');
  enter();
  // An empty line has none
  expect(text()).toBe('- Price 14 900 [04:07]\n- ');
  second = 4512;
  type('Early birds');
  second = null;
  enter();
  type('After the call');
  expect(text()).toBe('- Price 14 900 [04:07]\n- Early birds [75:12]\n- After the call');
});

test('a line that is emptied begins anew, and an old one without a time gets none', () => {
  const { type, text, at, select, key, view } = open('old');
  second = 5;
  select(at('old', 3));
  type('er');
  expect(text()).toBe('older');
  view.dispatch(view.state.tr.delete(at('older'), at('older', 5)));
  second = 9;
  type('new');
  expect(text()).toBe('new [00:09]');
  for (let i = 0; i < 3; i++) if (!key('Backspace', 8)) view.dispatch(view.state.tr.delete(view.state.selection.from - 1, view.state.selection.from));
  expect(text()).toBe('');
});

test('both halves of a line have its time, and of two that are put together the upper one counts', () => {
  const { enter, key, text, at, select } = open('- Price 14 900 [04:06]\n- Early birds [05:07]\nNo time\nWith [00:09]');
  second = 600;
  select(at('Price', 5));
  enter();
  expect(text()).toBe('- Price [04:06]\n-  14 900 [04:06]\n- Early birds [05:07]\nNo time\nWith [00:09]');
  select(at('Early'));
  key('Backspace', 8);
  key('Backspace', 8);
  expect(text()).toBe('- Price [04:06]\n-  14 900Early birds [04:06]\nNo time\nWith [00:09]');
  select(at('With'));
  key('Backspace', 8);
  expect(text()).toBe('- Price [04:06]\n-  14 900Early birds [04:06]\nNo timeWith');
});

test('Enter goes on with the list, before a line it makes room, and at an empty item it ends the list', () => {
  const { enter, type, text, at, select } = open('3. a [00:01]\n  - [x] b [00:02]');
  select(at('b'));
  enter();
  expect(text()).toBe('3. a [00:01]\n  - [ ] \n  - [x] b [00:02]');
  select(at('b', 1));
  enter({ shiftKey: true });
  expect(text()).toBe('3. a [00:01]\n  - [ ] \n  - [x] b [00:02]\n  - [ ] ');
  enter();
  expect(text()).toBe('3. a [00:01]\n  - [ ] \n  - [x] b [00:02]\n- [ ] ');
  enter();
  type('c');
  select(at('a'));
  enter();
  expect(text()).toBe('3. \n4. a [00:01]\n  - [ ] \n  - [x] b [00:02]\nc');
});

/** Every key and input that takes something away or puts lines together has to leave the words of the other lines */
const DEEP = '- a\n  - b [00:02]\n    - c [00:03]\n  - d [00:04]\n- e';

test('an item that comes out takes the ones after it along, also if it has some already', () => {
  const { key, text, at, select, enter, view, undo } = open(DEEP);
  select(at('b', 1));
  expect(key('Tab', 9, { shiftKey: true })).toBe(true);
  expect(text()).toBe('- a\n- b [00:02]\n  - c [00:03]\n  - d [00:04]\n- e');
  // There is nowhere to go, and the focus stays
  expect(key('Tab', 9, { shiftKey: true })).toBe(true);
  undo();
  expect(text()).toBe(DEEP);
  select(at('b'), at('c', 1));
  key('Tab', 9, { shiftKey: true });
  expect(text()).toBe('- a\n- b [00:02]\n  - c [00:03]\n  - d [00:04]\n- e');
  undo();
  const inner = at('b');
  select(inner);
  view.dispatch(view.state.tr.delete(inner, inner + 1));
  enter();
  expect(text()).toBe('- a\n- \n  - c [00:03]\n  - d [00:04]\n- e');
});

test('Backspace on an emptied line leaves the lines inside of it, whatever is above', () => {
  for (const above of ['Plan\n\n', '\n', '- x\n  - \n', 'Plan\n']) {
    const { key, text, at, select, view, undo } = open(`${above}- b\n  - Ask Anna [00:10]\n  - Ask Boris\n- c`);
    select(at('b'));
    view.dispatch(view.state.tr.delete(at('b'), at('b', 1)));
    key('Backspace', 8);
    expect(text()).toBe(`${above}\n  - Ask Anna [00:10]\n  - Ask Boris\n- c`);
    key('Backspace', 8);
    expect(text()).toBe(`${above}- Ask Anna [00:10]\n- Ask Boris\n- c`);
    // At the end of the line above
    const { $from } = view.state.selection;
    expect([$from.parent.textContent, $from.parentOffset]).toEqual(above === 'Plan\n' ? ['Plan', 4] : ['', 0]);
    undo();
    expect(text()).toContain('\n  - Ask Anna [00:10]\n  - Ask Boris\n- c');
  }
  // It comes out first, and an item without a mark is a text
  const { key, text, at, select } = open(DEEP);
  select(at('b'));
  key('Backspace', 8);
  key('Backspace', 8);
  expect(text()).toBe('- a\nb [00:02]\n  - c [00:03]\n  - d [00:04]\n- e');
});

test('Delete takes an empty line away, and the cursor is at the beginning of the next one', () => {
  const { key, text, at, select, type } = open('one [01:00]\n\n- two [02:00]\n  - \n\n  - three\nEnd');
  select(at('two') - 4);
  expect(key('Delete', 46)).toBe(true);
  type('x');
  expect(text()).toBe('one [01:00]\n- xtwo [02:00]\n  - \n\n  - three\nEnd');
  select(at('xtwo', 4) + 4);
  key('Delete', 46);
  expect(text()).toBe('one [01:00]\n- xtwo [02:00]\n\n  - three\nEnd');
  key('Delete', 46);
  type('y');
  expect(text()).toBe('one [01:00]\n- xtwo [02:00]\n- ythree\nEnd');
  // Nothing comes after it
  const last = open('a\n');
  last.select(last.at('a', 1) + 4);
  last.key('Delete', 46);
  expect(last.text()).toBe('a\n');
});

test('Delete at the end of a line puts the next one there, and what is inside of that comes up', () => {
  const { key, text, at, select, view, undo } = open(DEEP);
  select(at('a', 1));
  key('Delete', 46);
  expect(text()).toBe('- ab\n  - c [00:03]\n  - d [00:04]\n- e');
  expect(view.state.selection.from).toBe(at('ab', 1));
  key('Delete', 46);
  key('Delete', 46);
  // There it is in the line
  expect(text()).toBe('- ab\n  - c [00:03]\n  - d [00:04]\n- e');
  select(at('d', 1));
  key('Delete', 46);
  expect(text()).toBe('- ab\n  - c [00:03]\n  - de [00:04]');
  // Nothing comes after the last one, also if it is inside of another
  select(at('de', 2));
  expect(key('Delete', 46)).toBe(true);
  expect(text()).toBe('- ab\n  - c [00:03]\n  - de [00:04]');
  for (let i = 0; i < 9; i++) undo();
  expect(text()).toBe(DEEP);
});

test('the other delete keys of macOS put lines together too, and take several away', () => {
  const isMac = /Mac/.test(globalThis.navigator?.platform ?? ''), command = { [isMac ? 'metaKey' : 'ctrlKey']: true }, control = { ctrlKey: true };
  const keys: Array<[string, number, object, number]> = [['h', 72, control, -1], ['d', 68, control, 1], ['k', 75, control, 1], ['Delete', 46, { altKey: true }, 1], ['Delete', 46, command, 1]];
  for (const [name, code, held, side] of keys) {
    const { key, text, at, select } = open('abcd [00:01]\nef [00:02]\n  - ghij [00:03]');
    // In a line the system knows how much
    select(at('ef', 1));
    expect(key(name, code, held)).toBe(false);
    select(side < 0 ? at('ef') : at('abcd', 4));
    expect(key(name, code, held)).toBe(true);
    expect(text()).toBe('abcdef [00:01]\n- ghij [00:03]');
    select(at('abcdef', 2), at('ghij', 2));
    expect(key(name, code, held)).toBe(true);
    expect(text()).toBe('abij [00:01]');
  }
});

test('with another key held Backspace does the same at the beginning of a line and over several', () => {
  for (const held of [{ altKey: true }, { shiftKey: true }, { [/Mac/.test(globalThis.navigator?.platform ?? '') ? 'metaKey' : 'ctrlKey']: true }]) {
    const { key, text, at, select } = open('- abcd [00:01]\n- ef [00:02]\n  - ghij [00:03]');
    select(at('ef', 1));
    // The system deletes a word
    expect(key('Backspace', 8, held)).toBe(false);
    select(at('ef'));
    expect(key('Backspace', 8, held)).toBe(true);
    expect(text()).toBe('- abcd [00:01]\nef [00:02]\n  - ghij [00:03]');
    select(at('abcd', 2), at('ghij', 2));
    key('Backspace', 8, held);
    expect(text()).toBe('- abij [00:01]');
  }
});

test('a new line that the system makes is an Enter, as after an accented letter', () => {
  for (const kind of ['insertParagraph', 'insertLineBreak']) {
    const { input, text, at, select } = open('- abcd [00:09]\n- next');
    select(at('abcd', 2));
    expect(input(kind)).toBe(true);
    expect(text()).toBe('- ab [00:09]\n- cd [00:09]\n- next');
  }
});

test('a text of the system with several lines comes in as if it was pasted', () => {
  const { input, text, at, select } = open('- abcd [00:09]\n- next');
  select(at('abcd', 2));
  second = 30;
  expect(input('insertText', 'one\r\ntwo\n\nthree')).toBe(true);
  expect(text()).toBe('- abone [00:09]\ntwo [00:30]\n\nthreecd [00:30]\n- next');
});

test('a text of the system keeps its lines after a letter too, where WebKit puts it in line by line', async () => {
  const { input, type, text, at, select } = open('- abcd [00:09]\n- next');
  select(at('abcd', 4));
  // The page does this itself
  expect(input('insertText', 'x')).toBe(false);
  type('xone');
  // The page would put the rest into the line above
  expect(['insertParagraph', 'insertText', 'insertParagraph', 'insertText'].map((kind, line) => input(kind, [null, '- [ ] two', null, 'three'][line]))).toEqual([true, true, true, true]);
  expect(text()).toBe('- abcdxone [00:09]\n- [ ] two\n- [ ] three\n- next');
  await Bun.sleep(5);
  expect(input('insertText', 'y')).toBe(false);
});

test('a text that the system puts in the place of another one comes in with all its lines', () => {
  const { replace, text, at } = open('- abcd [00:09]\n- next [00:10]');
  // A correction of a word is for the page
  expect(replace(at('abcd', 1), at('abcd', 3), 'xy')).toBe(false);
  expect(replace(at('abcd', 1), at('abcd', 3), 'one\r\ntwo')).toBe(true);
  expect(text()).toBe('- aone [00:09]\ntwod\n- next [00:10]');
  expect(replace(at('twod', 3), at('next', 2), 'x')).toBe(true);
  expect(text()).toBe('- aone [00:09]\ntwoxxt');
});

test('a key right after an accented letter is for the editor, but not the one that has confirmed a word', () => {
  const { tell, isTaken, text, at, select, view } = open('- a\n- é');
  const press = (key: string, keyCode: number, timeStamp: number) => isTaken({ type: 'keydown', key, keyCode, timeStamp });
  select(at('é', 1));
  tell({ type: 'compositionend', timeStamp: 1000 });
  // An input method has taken this one, and WebKit says so with its code
  expect(press('Enter', 229, 1001)).toBe(false);
  expect(press('x', 88, 1100)).toBe(false);
  expect(press('Tab', 9, 1200)).toBe(true);
  expect(text()).toBe('- a\n  - é');
  expect(press('Enter', 13, 1300)).toBe(true);
  expect(text()).toBe('- a\n  - é\n  - ');
  // ProseMirror takes them again
  expect(press('Enter', 13, 1600)).toBe(false);
  view.editable = false;
  expect(press('Enter', 13, 1400)).toBe(false);
});

test('a text over several lines takes their place, and any other goes its own way', () => {
  const { input, text, at, select, view, tell } = open('- abcd [00:01]\n- ef [00:02]\n  - ghij [00:03]\nkl');
  const isForEditor = () => !tell({ type: 'keypress' });
  select(at('abcd', 1), at('abcd', 2));
  expect([input('insertText', 'x'), isForEditor(), input('deleteContentBackward')]).toEqual([false, true, false]);
  select(at('abcd', 2), at('ghij', 2));
  // ProseMirror would take the first letter of a key that has many
  expect(isForEditor()).toBe(false);
  // What cannot be held back is left to ProseMirror, and so is a word that an input method has not finished
  expect(input('insertCompositionText', 'k', false)).toBe(false);
  view.composing = true;
  expect(input('insertText', 'k')).toBe(false);
  view.composing = false;
  expect(input('insertText', 'one two 😀')).toBe(true);
  expect(text()).toBe('- abone two 😀ij [00:01]\nkl');
  view.editable = false;
  expect(input('insertText', 'a\nb')).toBe(false);
});

test('a heading has no time, and after it comes a plain line', () => {
  const { enter, type, text, at, select, key } = open('');
  second = 7;
  type('# Plan');
  enter();
  type('a');
  expect(text()).toBe('# Plan\na [00:07]');
  // The line has kept the time for the case that it becomes another one
  select(at('Plan'));
  key('Backspace', 8);
  expect(text()).toBe('Plan [00:07]\na [00:07]');
});

test('moving and indenting keep the time', () => {
  const { notes, key, text, at, select } = open('- a [00:01]\n- b [00:02]\n- c [00:03]');
  second = 50;
  select(at('b', 1));
  key('Tab', 9);
  expect(text()).toBe('- a [00:01]\n  - b [00:02]\n- c [00:03]');
  key('Tab', 9, { shiftKey: true });
  notes.editor.moveBlocksUp();
  expect(text()).toBe('- b [00:02]\n- a [00:01]\n- c [00:03]');
});

test('undo brings lines back with their times, and those without a time without one', () => {
  const { text, at, select, cut, undo, redo } = open('- a [00:01]\n- b\n- c [00:03]');
  second = 50;
  select(at('a'), at('c', 1));
  cut();
  expect(text()).toBe('');
  undo();
  expect(text()).toBe('- a [00:01]\n- b\n- c [00:03]');
  redo();
  expect(text()).toBe('');
});

test('undo takes the time away with the words, and redo brings the old one back', () => {
  const { type, text, undo, redo } = open('');
  second = 5;
  type('a');
  second = 70;
  undo();
  expect(text()).toBe('');
  redo();
  expect(text()).toBe('a [00:05]');
});

test('undo does not go back to a time before the notes were there', () => {
  const { text, undo } = open('1. a\n2. b');
  undo();
  expect(text()).toBe('1. a\n2. b');
});

test('cut and paste inside of the notes keep the times, and other programs do not get them', () => {
  const { text, at, select, cut, copy, paste } = open('- a [00:01]\n  - b [00:02]\n- c [00:03]\n\nEnd');
  second = 99;
  select(at('a'), at('b', 1));
  const taken = cut();
  expect([taken, text()]).toEqual(['- a\n  - b', '- c [00:03]\n\nEnd']);
  select(at('End', 3));
  paste(taken);
  expect(text()).toBe('- c [00:03]\n\nEnda\n  - b [00:02]');
  select(at('c'), at('c', 1));
  expect(copy()).toBe('c');
  // Words of one line
  select(at('Enda', 4));
  paste('c');
  expect(text()).toContain('Endac\n');
});

test('lines that are copied into the notes of another meeting leave their times there', () => {
  const first = open('- Budget [05:12]\n- Later [75:12]');
  first.select(first.at('Budget'), first.at('Later', 5));
  const taken = first.copy();
  const finished = open('');
  finished.paste(taken);
  expect(finished.text()).toBe('- Budget\n- Later');
  second = 30;
  const recorded = open('');
  recorded.paste(taken);
  expect(recorded.text()).toBe('- Budget [00:30]\n- Later [00:30]');
});

test('a line that is written over as a whole keeps its time', () => {
  const { text, at, select, paste } = open('- Budget [05:12]\nEnd');
  select(at('Budget'), at('Budget', 6));
  paste('Price');
  expect(text()).toBe('- Price [05:12]\nEnd');
});

test('a text from another program comes in as lines, where the cursor is', () => {
  const { text, at, select, paste } = open('- before after\n  - inside\n\nEnd');
  select(at('before', 7));
  paste('one\r\n- two\r\n  - three ');
  expect(text()).toBe('- before one\n- two\n  - three after\n    - inside\n\nEnd');
  select(at('End') - 4);
  paste('1. x\n2. y [04:06]');
  expect(text()).toBe('- before one\n- two\n  - three after\n    - inside\n1. x\n2. y [04:06]\nEnd');
  // In the middle of a line nothing is a mark
  select(at('End', 3));
  paste('- 5 [00:01]');
  expect(text()).toEndWith('\nEnd- 5 [00:01]');
});

test('only an item takes Tab, and a line inside of another one', () => {
  const { notes, at, select, key } = open('Plain\n- a\n  more\n- b');
  const takes = (words: string) => { select(at(words)); return notes.takesTab(); };
  expect(['Plain', 'a', 'more', 'b'].map(takes)).toEqual([false, true, true, true]);
  // Also where it changes nothing, so that the focus stays
  select(at('a'));
  expect(key('Tab', 9)).toBe(true);
});

test('notes from before are not changed by being opened', () => {
  const pieces = ['a', ' ', '  ', '\t', '\n', '\n', '\n\n\n\n\n', '\r\n', '- ', '* ', '1. ', '3. ', '# ', '#tag', '- [ ] ', '- [x] ', '[] ', ' [05:12]', '<b>', '&amp;', '\\', '**', '👩‍👩‍👧', '\u00a0', '\u2028'];
  let state = 16;
  const next = (below: number) => { state = (state * 48271) % 2147483647; return state % below; };
  for (let i = 0; i < 300; i++) {
    const text = `a${Array.from({ length: next(16) }, () => pieces[next(pieces.length)]).join('')}`;
    const { notes, view } = open(text);
    // The first thing that the editor does is to count the lists
    view.dispatch(view.state.tr);
    expect(notes.text()).toBe(text);
  }
});

/** What the page has of a line */
function drawn(text: string, onShowTime?: (second: number) => void) {
  const { notes, view } = open(text);
  notes.onShowTime = onShowTime;
  const make = view.state.plugins.map(({ props }: any) => props.nodeViews?.blockContainer).find(Boolean);
  const first = () => view.state.doc.firstChild.firstChild;
  const line = make(first());
  return { notes, view, line, first, time: () => line.dom.children[1].children[0] };
}

test('the time of a line is a button only if it leads somewhere', () => {
  const show = mock((_second: number) => {});
  const { notes, line, time } = drawn('- a [75:12]', show);
  expect([time().tag, time().textContent]).toEqual(['button', '1:15:12']);
  time().handlers.click();
  expect(show.mock.calls).toEqual([[4512]]);
  // The editor leaves it alone
  expect([line.stopEvent({ target: time() }), line.ignoreMutation({ target: time() }), line.stopEvent({ target: line.contentDOM })]).toEqual([true, true, false]);
  notes.onShowTime = undefined;
  for (const each of notes.views) each.draw();
  expect([time().tag, time().textContent]).toEqual(['span', '1:15:12']);
  line.destroy();
  expect(notes.views.size).toBe(0);
});

test('a line stays the same element when it gets its time, so that an input method can finish its word', () => {
  const { view, line, first, time } = drawn('');
  const { dom, contentDOM } = line;
  expect(time()).toBeUndefined();
  second = 5;
  view.dispatch(view.state.tr.insertText('k', 3));
  expect(line.update(first())).toBe(true);
  expect([time().textContent, line.dom === dom, line.contentDOM === contentDOM, dom.children[0] === contentDOM]).toEqual(['00:05', true, true, true]);
  // As a heading it shows none
  view.dispatch(view.state.tr.setNodeMarkup(2, view.state.schema.nodes.heading));
  line.update(first());
  expect([first().attrs.time, time()]).toEqual([5, undefined]);
});

test('a box stays the same element when it is ticked, so that the keyboard does not lose it', () => {
  const { view, notes } = open('- [ ] a');
  const draw = (notes.editor._tiptapEditor as any).extensionManager.nodeViews.checkListItem;
  const first = () => view.state.doc.firstChild.firstChild.firstChild;
  const line = draw(first(), view, () => 2, []), box = line.dom.querySelector('input');
  const states = [true, false].map((checked) => {
    view.dispatch(view.state.tr.setNodeAttribute(2, 'checked', checked));
    return [line.update(first()), line.dom.querySelector('input') === box, box.checked, line.dom.dataset.checked];
  });
  expect(states).toEqual([[true, true, true, 'true'], [true, true, false, undefined]]);
});

test('notes that cannot be changed say so, and can be reached with Tab', () => {
  const { notes, view } = open('a');
  let isEditable = true;
  Object.defineProperty(notes.editor, 'isEditable', { get: () => isEditable });
  const attributes = () => Object.assign({}, ...view.state.plugins.map(({ props }: any) => (typeof props.attributes === 'function' ? props.attributes(view.state) : props.attributes)));
  expect(attributes()).not.toHaveProperty('aria-readonly');
  isEditable = false;
  expect(attributes()).toMatchObject({ 'aria-readonly': 'true', tabindex: '0' });
});

test('a click below the text goes to its end', () => {
  const { view, ask, at, select } = open('first\nlast');
  view.dom = { firstElementChild: { getBoundingClientRect: () => ({ bottom: 50 }) } };
  select(at('first'));
  expect(ask('handleClick', 0, { clientY: 40 })).toBe(false);
  expect(view.state.selection.from).toBe(at('first'));
  expect(ask('handleClick', 0, { clientY: 51 })).toBe(true);
  expect(view.state.selection.from).toBe(at('last', 4));
});

test('the cursor of another field comes along', () => {
  const { notes, view, at } = open('- Budget [12:40]\nAsk Anna');
  const focus = view.focus = mock(() => {});
  notes.focus(1, 5);
  expect([view.state.selection.from, focus.mock.calls.length]).toEqual([at('Ask', 3), 1]);
  notes.focus(0, 99);
  expect(view.state.selection.from).toBe(at('Budget'));
});
