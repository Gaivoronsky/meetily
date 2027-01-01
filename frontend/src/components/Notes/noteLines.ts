import { BlockNoteEditor, BlockNoteSchema, blockToNode, defaultBlockSpecs, type PartialBlock } from '@blocknote/core';
import { isHistoryTransaction } from '@tiptap/pm/history';
import { Fragment, type Node, NodeRange, type ResolvedPos, Slice } from '@tiptap/pm/model';
import { type EditorState, Plugin, Selection, TextSelection, type Transaction } from '@tiptap/pm/state';
import { ReplaceAroundStep } from '@tiptap/pm/transform';
import type { EditorView, NodeView, ViewMutationRecord } from '@tiptap/pm/view';
import { lineTime } from '@/components/shared/lineTime';
import { hasWords, isItem, type NoteLine, readNotes, withTypedNumbers, writeNotes } from '@/lib/notesText';

/** Parts of BlockNote for what notes do not have, such as links, and its clipboard: ours is below */
const NOT_NEEDED = [
  'link', 'placeholder', 'formattingToolbar', 'linkToolbar', 'sideMenu', 'filePanel', 'showSelection', 'dropFile', 'dropCursor', 'copyToClipboard', 'pasteFromClipboard',
];

/** At the beginning of a line. They are not BlockNote's: there "+ " is a bullet too, and "[] " makes a box anywhere */
const MARKS: Array<[RegExp, NoteLine['type'], (mark: string) => object]> = [
  [/^-[ \u00a0]$/, 'bulletListItem', () => ({})],
  [/^([1-9]\d{0,2})\.[ \u00a0]$/, 'numberedListItem', (number) => (number === '1' ? {} : { start: Number(number) })],
  [/^(#{1,3})[ \u00a0]$/, 'heading', (signs) => ({ level: signs.length })],
  [/^\[([ xX]?)\][ \u00a0]$/, 'checkListItem', (tick) => ({ checked: /x/i.test(tick) })],
];

/** The ID that the editor knows a line by. A copy of it has none yet */
type EditorLine = NoteLine & { id?: string };
type NoteBlock = PartialBlock<any, any, any>;

function blocksOf(lines: EditorLine[]): NoteBlock[] {
  const top: NoteBlock[] = [];
  /** Where the next line goes, by its depth */
  const places = [top];
  for (const { id, type, depth, text, time, level, checked, start } of lines) {
    const children: NoteBlock[] = [];
    places[depth].push({ id, type, content: text, children, props: { time, ...(level && { level }), ...(start && { start }), ...(checked && { checked }) } });
    places.splice(depth + 1, Infinity, children);
  }
  return top;
}

/** The lines of a document or of a part of it, the first one at the left */
function linesOf(doc: Node, from = 0, to = doc.content.size): EditorLine[] {
  const lines: EditorLine[] = [];
  doc.nodesBetween(from, to, (node, pos, line) => {
    if (!node.isTextblock) return true;
    const { level, checked, index, start } = node.attrs, { id, time } = line!.attrs;
    lines.push({
      id, time, level, checked, start: Number(index ?? start ?? 1), type: node.type.name as NoteLine['type'], depth: doc.resolve(pos).depth / 2,
      text: node.textBetween(Math.max(0, from - pos - 1), Math.min(node.content.size, to - pos - 1), undefined, '\n'),
    });
    return false;
  });
  const left = Math.min(...lines.map(({ depth }) => depth));
  let depth = -1;
  return lines.map((line) => ({ ...line, depth: depth = Math.min(line.depth - left, depth + 1) }));
}

/** What is selected, as new lines. Of a line that is not selected from its beginning there are only the words */
function selectedLines({ doc, selection: { $from, $to } }: EditorState): NoteLine[] {
  const lines = linesOf(doc, $from.pos, $to.pos), last = lines.length - 1;
  return lines.map((line, index) => {
    const isPart = index === 0 ? last === 0 || $from.parentOffset > 0 : index === last && $to.parentOffset === 0;
    return { ...line, id: undefined, ...(isPart && { type: 'paragraph' }) };
  });
}

/** Everything that is selected is in one line */
const isInLine = ({ $from, $to }: Selection) => $from.parent.isTextblock && $from.sameParent($to);

/** The number of the item above the line that begins at `start` */
const numberAbove = (doc: Node, start: number) => Number(doc.resolve(start).nodeBefore?.firstChild!.attrs.index) || undefined;

/**
 * Puts a text where the cursor is. Only an empty line becomes what the first one of the text is, any other gets that as words.
 * `own` are the lines of the text if it is from these notes: they have their times, and are counted anew.
 */
function insertLines(tr: Transaction, text: string, own?: NoteLine[]): Transaction {
  const { $from } = tr.deleteSelection().selection;
  const line = $from.node(-1), start = $from.before(-1);
  const [now, ...below] = linesOf(line), [first, ...others] = own ?? readNotes(text).lines;
  const rest = now.text.slice($from.parentOffset), above = numberAbove(tr.doc, start);
  // It was counted before the lines above it were deleted
  if (above) now.start = above + 1;
  const begun: EditorLine = now.text
    ? { ...now, text: now.text.slice(0, $from.parentOffset) + (own ? first.text : text.split('\n', 1)[0]) }
    : { ...(first.type === 'paragraph' ? now : first), id: now.id, text: first.text, time: first.time ?? now.time };
  const all: EditorLine[] = own ? [begun, ...others] : withTypedNumbers([begun, ...others], above);
  // What was behind the cursor is behind the last line then, and what was inside of the line is inside of that
  const last = all.pop()!;
  all.push({ ...last, text: last.text + rest }, ...below.map((each) => ({ ...each, depth: each.depth + last.depth })));
  const nodes = blocksOf(all).map((block) => blockToNode(block, line.type.schema));
  tr.replaceWith(start, $from.after(-1), nodes);
  const end = nodes.reduce((position, { nodeSize }) => position + nodeSize, start);
  const behind = 2 * (last.depth + 1) + (line.childCount > 1 ? line.child(1).nodeSize : 0) + rest.length;
  return tr.setSelection(TextSelection.create(tr.doc, end - behind)).scrollIntoView();
}

/** Enter. Both halves have the time of the line, and a new line has none until something is in it */
function splitLine(tr: Transaction): boolean {
  const { $from } = tr.deleteSelection().selection;
  const { parent: text } = $from, { blockContainer, paragraph: plain } = tr.doc.type.schema.nodes;
  const isOfList = isItem(text.type.name);
  const next = isOfList ? text.type : plain;
  if (isOfList && text.content.size === 0) {
    tr.setNodeMarkup($from.before(), plain);
  } else if ($from.parentOffset === 0) {
    // The line goes down with everything that it has
    tr.insert($from.before(-1), blockContainer.create(null, next.create({ start: text.attrs.start })));
  } else {
    tr.split($from.pos, 2, [{ type: blockContainer, attrs: { time: $from.node(-1).attrs.time } }, { type: next }]);
  }
  tr.scrollIntoView();
  return true;
}

/**
 * Takes lines out of the one that they are inside of. What comes after them there is inside of the last one then. The command for
 * lists makes a group of its own for that, also if there is one already, and a line can have only one.
 */
function liftLines(tr: Transaction): boolean {
  const { $from, $to } = tr.selection, { blockContainer, blockGroup } = tr.doc.type.schema.nodes;
  let range = $from.blockRange($to, ({ type }) => type === blockGroup);
  if (!range || range.depth === 1) return false;
  const { depth, end } = range, last = $to.end(depth);
  if (end < last) {
    // 2 with a group, whose end goes behind the others. Otherwise they get one
    const open = tr.doc.resolve(end).nodeBefore!.childCount;
    const ends = new Slice(Fragment.from(blockContainer.create(null, blockGroup.create())), open, 0);
    tr.step(new ReplaceAroundStep(end - open, last, end, last, ends, 2 - open, true));
    range = new NodeRange(tr.doc.resolve($from.pos), tr.doc.resolve(last), depth);
  }
  tr.lift(range, depth - 2).scrollIntoView();
  return true;
}

/** Takes a line away. What is inside of it comes up */
function removeLine(tr: Transaction, $line: ResolvedPos) {
  const start = $line.before(-1), end = $line.after(-1), inside = $line.node(-1).maybeChild(1);
  // With the group that it is in, if it is alone there
  if (inside) tr.replaceWith(start, end, inside.content); else tr.deleteRange(start, end);
}

/**
 * An empty line goes. BlockNote would delete what is inside of it too, or do nothing. The cursor goes to the end of the line above (-1),
 * or to the beginning of the next one.
 */
function deleteEmptyLine(tr: Transaction, side: -1 | 1): boolean {
  const { $from, empty } = tr.selection;
  if (!empty || !$from.parent.isTextblock || $from.parent.content.size > 0) return false;
  const start = $from.before(-1);
  if (!Selection.findFrom(tr.doc.resolve(side < 0 ? start : $from.after()), side, true)) return false;
  removeLine(tr, $from);
  tr.setSelection(Selection.findFrom(tr.doc.resolve(tr.mapping.map(start, -1)), side, true)!).scrollIntoView();
  return true;
}

/** Delete at the end of a line puts the next one there. BlockNote does nothing if that is inside of it, and can fail if there is none */
function joinNextLine(tr: Transaction): boolean {
  const { $from, empty } = tr.selection;
  if (!empty || $from.parentOffset < $from.parent.content.size) return false;
  const next = Selection.findFrom(tr.doc.resolve($from.after()), 1, true)?.$from;
  if (next) {
    removeLine(tr, next);
    tr.insert($from.pos, next.parent.content).setSelection(TextSelection.create(tr.doc, $from.pos)).scrollIntoView();
  }
  return true;
}

/** Does what the editor does at this key */
const press = (view: EditorView, event: Pick<KeyboardEvent, 'key' | 'keyCode'>) => (
  Boolean(view.someProp('handleKeyDown', (handle) => handle(view, event as KeyboardEvent)))
);

/** As BlockNote draws it, with its time. The text stays the same element when the time changes: an input method can be in the middle of a word */
class LineView implements NodeView {
  readonly dom = document.createElement('div');
  readonly contentDOM = document.createElement('div');
  private readonly place = document.createElement('div');

  constructor(private line: Node, private readonly notes: NoteLines) {
    this.dom.className = 'bn-block-outer';
    this.dom.dataset.nodeType = 'blockOuter';
    this.contentDOM.className = 'bn-block';
    this.contentDOM.dataset.nodeType = 'blockContainer';
    this.place.contentEditable = 'false';
    this.dom.append(this.contentDOM, this.place);
    this.draw();
    notes.views.add(this);
  }

  update(line: Node): boolean {
    this.line = line;
    this.draw();
    return true;
  }

  draw() {
    const { id, time } = this.line.attrs, { onShowTime } = this.notes;
    for (const element of [this.dom, this.contentDOM]) element.dataset.id = id;
    const isShown = time !== null && this.line.firstChild!.type.name !== 'heading';
    const shown = isShown ? `${time} ${onShowTime ? 'button' : 'text'}` : '';
    if (this.place.dataset.time === shown) return;
    this.place.dataset.time = shown;
    this.place.replaceChildren(...(isShown ? [lineTime(time, onShowTime && (() => this.notes.onShowTime?.(time)))] : []));
  }

  destroy() { this.notes.views.delete(this); }
  stopEvent({ target }: Event) { return this.place.contains(target as globalThis.Node); }
  ignoreMutation({ target }: ViewMutationRecord) { return this.place.contains(target); }
}

/**
 * The notes of a meeting in an editor. The time of a line is an attribute of it and no text, so it goes with the line wherever
 * that goes, and Undo brings it back.
 */
export class NoteLines {
  /** The second of the recording that goes on. Otherwise new lines get no time */
  now: () => number | null = () => null;
  onShowTime?: (second: number) => void;
  readonly views = new Set<LineView>();
  readonly editor: BlockNoteEditor<any, any, any>;
  private readonly lineEnd: string;
  /** What was copied or cut here last, with its times. Everybody else gets only the text, also the notes of another meeting */
  private copied: { text: string; lines: NoteLine[] } | null = null;
  /** When the last accented letter or word of an input method was finished */
  private composedAt = -Infinity;
  /** The system is putting in a text, line by line */
  private isInText = false;

  constructor(text: string, label: string) {
    const { lines, lineEnd } = readNotes(text);
    this.lineEnd = lineEnd;
    this.editor = BlockNoteEditor.create<any, any, any>({
      schema: this.schema(),
      initialContent: blocksOf(lines),
      animations: false,
      trailingBlock: false,
      disableExtensions: NOT_NEEDED,
      // BlockNote says that there is a list to choose from
      domAttributes: { editor: { class: 'is-notes', role: 'textbox', 'aria-label': label, 'aria-multiline': 'true', 'aria-haspopup': 'false', 'aria-autocomplete': 'none' } },
      // Only the rules of `schema`
      _tiptapOptions: { enableInputRules: ['paragraph'], enablePasteRules: false },
    });
  }

  /** Without a word there is nothing to save */
  text(): string {
    const lines = linesOf(this.editor.prosemirrorState.doc);
    return lines.some(({ text }) => hasWords(text)) ? writeNotes({ lines, lineEnd: this.lineEnd }) : '';
  }

  /** There is one plain line with nothing in it */
  isEmpty(): boolean {
    const lines = linesOf(this.editor.prosemirrorState.doc);
    return lines.length === 1 && lines[0].type === 'paragraph' && lines[0].text === '';
  }

  /** Puts the cursor into a line, before so many letters of its end */
  focus(line: number, behind: number) {
    const ends: Array<{ end: number; size: number }> = [];
    const { view } = this.editor._tiptapEditor;
    if (!view) return;
    view.state.doc.descendants(({ isTextblock, content: { size } }, pos) => { if (isTextblock) ends.push({ end: pos + 1 + size, size }); });
    const { end, size } = ends[Math.min(line, ends.length - 1)];
    view.dispatch(view.state.tr.setSelection(TextSelection.create(view.state.doc, end - Math.min(behind, size))));
    view.focus();
  }

  /** In a list Tab never leaves the text */
  takesTab(): boolean {
    const { $from } = this.editor.prosemirrorState.selection;
    return $from.depth > 3 || isItem($from.parent.type.name);
  }

  /**
   * What a line of notes can be, without styles, and what is different from BlockNote. That is in its paragraph, because it
   * takes no extension of ours: in the built page `@tiptap/react` has other classes than BlockNote.
   */
  private schema() {
    const notes = this;
    const { paragraph, heading, bulletListItem, numberedListItem, checkListItem } = defaultBlockSpecs;
    const box = checkListItem.implementation.node.extend({
      // BlockNote draws the line anew when its box is ticked. Whoever does that with the keyboard would lose the box
      addNodeView() {
        const draw = this.parent!();
        return (props) => {
          const view = draw(props), dom = view.dom as HTMLElement;
          const update = ({ attrs: { checked } }: Node) => {
            dom.querySelector('input')!.checked = checked;
            if (checked) dom.dataset.checked = 'true'; else delete dom.dataset.checked;
            return true;
          };
          return { ...view, update };
        };
      },
    });
    const node = paragraph.implementation.node.extend({
      // Before the keys of the others
      priority: 1000,
      addGlobalAttributes: () => [{ types: ['blockContainer'], attributes: { time: { default: null, rendered: false } } }],
      addInputRules: () => MARKS.map(([find, type, props]) => ({
        find,
        handler({ state: { tr, schema }, range, match }) {
          const { $from } = tr.selection, now = $from.parent.type.name;
          // An item can get its own mark: whoever types one in front of each line does not know that Enter has made it
          if (type !== 'heading' && now === 'heading') return null;
          const above = type === 'numberedListItem' && numberAbove(tr.doc, $from.before(-1));
          if (above && Number(match[1]) !== above + 1) return null;
          tr.delete(range.from, range.to).setNodeMarkup($from.before(), schema.nodes[type], props(match[1]));
          // Here, and not in `time`: after another change Backspace would not take the mark back
          if (!hasWords(tr.selection.$from.parent.textContent)) tr.setNodeAttribute($from.before(-1), 'time', null);
        },
      })),
      addKeyboardShortcuts() {
        const change = (how: (tr: Transaction) => boolean) => this.editor.commands.command(({ tr }) => how(tr));
        const enter = () => change((tr) => (tr.selection.empty && tr.selection.$from.parent.content.size === 0 && liftLines(tr)) || splitLine(tr));
        const backspace = () => change((tr) => {
          const { empty, $from } = tr.selection;
          return empty && $from.parentOffset === 0 && $from.parent.type.name === 'paragraph' && (liftLines(tr) || deleteEmptyLine(tr, -1));
        });
        /**
         * Other keys of macOS delete as much as the system says, in a line. At the edge of one, and over several, most would do nothing,
         * and Control+K would take the time of the line along, for Control+Y.
         */
        const like = (key: 'Backspace' | 'Delete', keyCode: number) => () => {
          const { view, state: { selection } } = this.editor, { $from, empty } = selection;
          const isAtEdge = empty && $from.parentOffset === (key === 'Delete' ? $from.parent.content.size : 0);
          return (isAtEdge || !isInLine(selection)) && press(view, { key, keyCode });
        };
        const likeBackspace = like('Backspace', 8), likeDelete = like('Delete', 46);
        return {
          Enter: enter,
          'Shift-Enter': enter,
          'Alt-Enter': enter,
          // Both never leave the text, also where there is nothing to do
          Tab: () => { notes.editor.nestBlock(); return true; },
          'Shift-Tab': () => { change(liftLines); return true; },
          Backspace: backspace,
          'Alt-Backspace': likeBackspace,
          'Mod-Backspace': likeBackspace,
          'Shift-Backspace': likeBackspace,
          'Ctrl-h': likeBackspace,
          Delete: () => change((tr) => deleteEmptyLine(tr, 1) || joinNextLine(tr)),
          'Alt-Delete': likeDelete,
          'Mod-Delete': likeDelete,
          'Ctrl-d': likeDelete,
          'Ctrl-k': likeDelete,
        };
      },
      addProseMirrorPlugins: () => [new Plugin({
        appendTransaction: (changes, before, state) => notes.time(changes, before, state),
        props: {
          nodeViews: { blockContainer: (line) => new LineView(line, notes) },
          // So that the last line does not stick to the edge
          scrollThreshold: 24,
          scrollMargin: 24,
          // Tab goes there, as to a field that is read-only
          attributes: (): Record<string, string> => (notes.editor.isEditable ? {} : { 'aria-readonly': 'true', tabindex: '0' }),
          handleClick: (view, _pos, event) => notes.clickBelow(view, event),
          handleDOMEvents: {
            copy: notes.copy, cut: notes.copy, paste: notes.paste, beforeinput: notes.beforeInput, keydown: notes.keyDown,
            compositionend: (_view, { timeStamp }) => { notes.composedAt = timeStamp; },
            // Over several lines ProseMirror would take only the first letter of a key, and a dictation types 20 with one
            keypress: ({ state }) => !isInLine(state.selection),
          },
        },
      })],
    });
    const specs = {
      paragraph: { ...paragraph, implementation: { ...paragraph.implementation, node } }, heading, bulletListItem, numberedListItem,
      checkListItem: { ...checkListItem, implementation: { ...checkListItem.implementation, node: box } },
    };
    return BlockNoteSchema.create({
      // The blocks have the time too, or a line that is moved with the keyboard would lose it
      blockSpecs: Object.fromEntries(Object.entries(specs).map(([name, { config, implementation }]) => [name, {
        config: { ...config, propSchema: { ...config.propSchema, time: { default: undefined, type: 'number' as const } } }, implementation,
      }])) as any,
      styleSpecs: {},
    });
  }

  /** A line gets the time when its first words come into it, and loses it with the last ones */
  private time(changes: readonly Transaction[], before: EditorState, { doc, tr }: EditorState): Transaction | null {
    // Undo brings the lines back with their times
    if (!changes.some(({ docChanged }) => docChanged) || changes.some(isHistoryTransaction)) return null;
    const second = this.now();
    /** Lines that had words already */
    const old = new Set(second === null ? [] : linesOf(before.doc).filter(({ text }) => hasWords(text)).map(({ id }) => id));
    doc.descendants((line, pos) => {
      if (line.type.name === 'blockContainer') {
        const { id, time } = line.attrs;
        if (!hasWords(line.firstChild!.textContent)) {
          if (time !== null) tr.setNodeAttribute(pos, 'time', null);
        } else if (time === null && second !== null && !old.has(id)) {
          tr.setNodeAttribute(pos, 'time', second);
        }
      }
      return !line.isTextblock;
    });
    return tr.docChanged ? tr : null;
  }

  /** The cursor goes to the end, as in a large text field, and not to the nearest place in the last line */
  private clickBelow(view: EditorView, event: MouseEvent): boolean {
    if (event.clientY <= view.dom.firstElementChild!.getBoundingClientRect().bottom) return false;
    view.dispatch(view.state.tr.setSelection(Selection.atEnd(view.state.doc)));
    return true;
  }

  private copy = (view: EditorView, event: ClipboardEvent): boolean => {
    if (view.state.selection.empty) return true;
    const lines = selectedLines(view.state);
    this.copied = { text: writeNotes({ lines: lines.map((line) => ({ ...line, time: null })), lineEnd: '\n' }), lines };
    event.preventDefault();
    event.clipboardData!.setData('text/plain', this.copied.text);
    if (event.type === 'cut' && view.editable) view.dispatch(view.state.tr.deleteSelection().scrollIntoView());
    return true;
  };

  private paste = (view: EditorView, event: ClipboardEvent): boolean => {
    event.preventDefault();
    const text = event.clipboardData!.getData('text/plain').replace(/\r\n?/g, '\n');
    if (!text || !view.editable) return true;
    view.dispatch(insertLines(view.state.tr, text, text === this.copied?.text ? this.copied.lines : undefined));
    return true;
  };

  /**
   * ProseMirror leaves out the first key within half a second after an accented letter or a word of an input method, because it could be
   * the Enter that has confirmed the word. In WebKit that has the code 229, and any other key is for the editor.
   */
  private keyDown = (view: EditorView, event: KeyboardEvent): boolean => {
    const isLeftOut = event.timeStamp - this.composedAt < 500 && event.keyCode !== 229;
    if (!isLeftOut || !view.editable || view.composing || !press(view, event)) return false;
    event.preventDefault();
    return true;
  };

  /**
   * What would get into the page without the editor: the Enter of an input method that also ends the line, Control+O, a text of the
   * system with several lines, and any text over several lines. The editor does not understand the lines that the page makes then, and
   * would lose what is in them.
   */
  private beforeInput = (view: EditorView, event: InputEvent): boolean => {
    const { inputType, data } = event, { tr } = view.state;
    if (!view.editable || view.composing || !event.cancelable) return false;
    if (inputType === 'insertParagraph' || inputType === 'insertLineBreak') {
      event.preventDefault();
      // After a typed letter WebKit puts a text in line by line, and the rest would go into the line above
      this.isInText = true;
      setTimeout(() => { this.isInText = false; });
      return press(view, { key: 'Enter', keyCode: 13 });
    }
    // A correction says by itself what it is for, and the editor does not know yet that this is selected
    const [range] = inputType === 'insertReplacementText' ? event.getTargetRanges() : [];
    if (range) {
      const { startContainer, startOffset, endContainer, endOffset } = range;
      const [from, to] = [view.posAtDOM(startContainer, startOffset), view.posAtDOM(endContainer, endOffset)].map((pos) => tr.doc.resolve(pos));
      tr.setSelection(TextSelection.between(from, to));
    }
    const text = (data ?? event.dataTransfer?.getData('text/plain'))?.replace(/\r\n?/g, '\n');
    const hasLines = this.isInText || text?.includes('\n');
    if (!text || (isInLine(tr.selection) && !hasLines)) return false;
    event.preventDefault();
    view.dispatch(hasLines ? insertLines(tr, text) : tr.insertText(text).scrollIntoView());
    return true;
  };
}
