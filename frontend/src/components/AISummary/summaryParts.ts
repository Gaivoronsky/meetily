import { BlockNoteExtension } from '@blocknote/core';
import type { Node } from '@tiptap/pm/model';
import { type EditorState, Plugin, TextSelection } from '@tiptap/pm/state';
import { Decoration, DecorationSet, type EditorView } from '@tiptap/pm/view';
import { timeAtEnd } from '@/lib/summaryTimes';
import { isLetter } from '@/lib/tasks';
import { formatDuration } from '@/lib/time';

/** In the editor, but not in its text: the editor gets none of its clicks and keys */
const APART = { side: -1, stopEvent: () => true, ignoreSelection: true };

/** Only an item of a list has a time. Something in it without text counts as one character, as it does in the document */
const timeOf = (node: Node) => (
  node.type.name.endsWith('ListItem') ? timeAtEnd(node.textBetween(0, node.content.size, undefined, '\ufffc')) : null
);

/**
 * A click at the end of a fact puts the cursor before its time, which is hidden then. Enter would take the time along into the
 * new item, where it was not said. So the cursor goes behind it first, and the editor does the rest.
 */
function keepTime({ state, dispatch }: EditorView, { key, shiftKey, altKey, ctrlKey, metaKey }: KeyboardEvent): boolean {
  const { $from, empty } = state.selection;
  const time = key === 'Enter' && !shiftKey && !altKey && !ctrlKey && !metaKey && empty ? timeOf($from.parent) : null;
  if (time && $from.parentOffset >= time.index) dispatch(state.tr.setSelection(TextSelection.create(state.doc, $from.end())));
  return false;
}

/** The tasks do not stand between the subject of a letter and its text */
function beginsLetter(paragraph: Node): boolean {
  const label = paragraph.firstChild;
  if (!label?.marks.some(({ type }) => type.name === 'bold')) return false;
  return isLetter(`**${label.textContent.trim()}**${paragraph.textBetween(label.nodeSize, paragraph.content.size, undefined, '\n')}`);
}

/**
 * What a summary shows besides its text: room for the tasks, and the times as buttons. All of that is only drawn, and the
 * document stays as it is. So it is saved and copied as before. See globals.css for the look.
 */
export class SummaryParts extends BlockNoteExtension {
  static key() { return 'summaryParts'; }

  /** As high as the tasks, which stand over it, see `TasksInPlace`. It stays the same one while the text around it changes */
  readonly place = document.createElement('div');
  /** The text has changed, so the place can be at another one */
  onDrawn?: () => void;
  onShowTime?: (second: number) => void;

  constructor() {
    super();
    this.addProsemirrorPlugin(new Plugin({
      props: { decorations: (state) => this.draw(state), handleKeyDown: keepTime },
      view: () => ({ update: () => this.onDrawn?.() }),
    }));
  }

  private draw({ doc, selection: { $from, $to } }: EditorState): DecorationSet {
    const first = doc.firstChild!.firstChild!, text = first.firstChild!;
    // After the first paragraph. Without one before everything
    const isAfter = text.type.name === 'paragraph' && !beginsLetter(text);
    const drawn = [Decoration.widget(isAfter ? 1 + first.nodeSize : 1, this.place, { ...APART, key: 'tasks' })];
    doc.descendants((node, pos) => {
      if (!node.isTextblock) return node.type.name !== 'table';
      const time = timeOf(node);
      if (!time) return false;
      const end = pos + node.nodeSize;
      // While somebody writes there, it is the text that it is
      const isWrittenIn = $from.parent === node && $to.parent === node;
      drawn.push(
        Decoration.inline(pos + 1 + time.index, end - 1, { class: isWrittenIn ? 'summary-time-text is-written-in' : 'summary-time-text' }),
        Decoration.widget(end, () => this.button(time.second), { ...APART, key: `time ${time.second}` }),
      );
      return false;
    });
    return DecorationSet.create(doc, drawn);
  }

  private button(second: number): HTMLElement {
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'summary-time';
    button.textContent = formatDuration(second);
    button.title = 'Show in the transcript';
    button.addEventListener('mousedown', (event) => event.preventDefault());
    button.addEventListener('click', () => this.onShowTime?.(second));
    return button;
  }
}
