import React from 'react';
import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { act, create, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';
import { VirtualizedTranscriptView } from '../../src/components/VirtualizedTranscriptView';

const texts = (node: ReactTestInstance | string): string[] =>
  typeof node === 'string' ? [node] : node.children.flatMap(texts);
function rows(props: React.ComponentProps<typeof VirtualizedTranscriptView>) {
  let view!: ReturnType<typeof create>;
  act(() => { view = create(<VirtualizedTranscriptView {...props} />); });
  return view.root.findAll((node) => typeof node.type === 'string' && String(node.props.id).startsWith('segment-')).map(texts);
}
const line = (timestamp: number, text: string, speaker?: string) => ({ id: String(timestamp), timestamp, text, speaker });

test('a name is shown where the speaker changes, and a line without a speaker is not given to the one before', () => {
  expect(rows({
    speakers: [{ key: 'spk_0', name: 'Anna', seconds: 9, person_id: null }],
    segments: [
      line(1, 'Hello.', 'spk_0'), line(5, 'Um, shall we begin?', 'spk_0'), line(65, 'Yes.', 'spk_1'),
      line(70, 'Sorry?'), line(3725, ' '),
    ],
  })).toEqual([
    ['Anna', '00:01', 'Hello.'], ['00:05', 'shall we begin?'], ['Speaker 2', '01:05', 'Yes.'],
    ['Unknown speaker', '01:10', 'Sorry?'], ['1:02:05', 'Silence'],
  ]);
});

test('a transcript without speakers has only times', () => {
  expect(rows({ segments: [line(1, 'Hello.'), line(5, 'Shall we begin?')] }))
    .toEqual([['00:01', 'Hello.'], ['00:05', 'Shall we begin?']]);
});

test('with a recording the times play from there, and the line that is heard is marked', () => {
  const played: number[] = [];
  let view!: ReturnType<typeof create>;
  const draw = (heardId: string | null, onPlayFrom?: (second: number) => void) => (
    <VirtualizedTranscriptView segments={[line(1, 'Hello.', 'spk_0'), line(65, 'Yes.'), { ...line(0, 'No time.'), hasNoTime: true }]} heardId={heardId} onPlayFrom={onPlayFrom} />
  );
  const heard = () => view.root.findAll(({ type, props }) => type === 'div' && props['aria-current'] === true).map(({ props }) => props.id);
  act(() => { view = create(draw(null, (second) => { played.push(second); })); });
  const times = () => view.root.findAllByType('button');
  expect(times().map(({ props }) => [props.children, props['aria-label'], props.tabIndex])).toEqual([['00:01', 'Play from 00:01', -1], ['01:05', 'Play from 01:05', -1]]);
  act(() => { times()[1].props.onClick(); });
  expect(played).toEqual([65]);
  expect(heard()).toEqual([]);
  act(() => { view.update(draw('65', () => {})); });
  expect(heard()).toEqual(['segment-65']);
  act(() => { view.update(draw(null)); });
  expect(times()).toEqual([]);
});

test('an empty transcript says what the page says, except while recording', () => {
  const text = (isRecording: boolean) => {
    let view!: ReturnType<typeof create>;
    act(() => { view = create(<VirtualizedTranscriptView segments={[]} isRecording={isRecording} emptyState="No transcript" />); });
    return texts(view.root).join(' ');
  };
  expect(text(false)).toBe('No transcript');
  expect(text(true)).toContain('Listening for speech...');
});

test('rows keep their height while the list is hidden, so that the place in the text is not lost', () => {
  let height = 100;
  const targetWindow = { setTimeout, clearTimeout, performance };
  // An element as far as the list measures it
  const createNodeMock = ({ props }: React.ReactElement<Record<string, unknown>>) => ({
    get offsetHeight() { return height; },
    offsetWidth: 300, scrollTop: 0, isConnected: true, ownerDocument: { defaultView: targetWindow },
    getAttribute: (name: string) => String(props[name]),
    addEventListener() {}, removeEventListener() {}, scrollTo() {},
  });
  const lines = (prefix: string) => Array.from({ length: 12 }, (_, index) => ({ ...line(index, 'Hello.'), id: prefix + index }));
  let view!: ReturnType<typeof create>;
  const element = (prefix: string) => <VirtualizedTranscriptView segments={lines(prefix)} disableAutoScroll />;
  const total = () => view.root.find((node) => typeof node.type === 'string' && node.props.style?.height !== undefined).props.style.height;
  act(() => { view = create(element('a'), { createNodeMock }); });
  expect(total()).toBe(1200);
  height = 0;
  act(() => { view.update(element('b')); });
  expect(total()).toBe(1200);
  act(() => { view.unmount(); });
});

describe('the line that the address leads to', () => {
  const [ROW, WINDOW] = [60, 600];
  const [realSetTimeout, realClearTimeout] = [globalThis.setTimeout, globalThis.clearTimeout];
  const originalDocument = Object.getOwnPropertyDescriptor(globalThis, 'document');
  let view: ReactTestRenderer | undefined;
  /** Those that take a mark away */
  let timers: Set<() => void>;
  /** Where the page went by itself */
  let jumps: Array<number | string>;
  /** Who waits for scrolling */
  let listeners: Set<() => void>;
  let list: { scrollTop: number };
  /** Of the list. 0 while the page shows something else instead */
  let height: number;
  let heightOf: (row: number) => number;
  /** Who waits for another height of an element */
  let observers: Map<unknown, (entries: unknown[]) => void>;
  let frames: Array<() => void>;

  beforeEach(() => {
    [timers, jumps, listeners] = [new Set(), [], new Set()];
    [height, heightOf, observers, frames] = [WINDOW, () => ROW, new Map(), []];
    globalThis.setTimeout = ((action: () => void, time?: number, ...rest: unknown[]) => {
      if (time !== 3000) return realSetTimeout(action, time, ...rest);
      timers.add(action);
      return action;
    }) as unknown as typeof setTimeout;
    globalThis.clearTimeout = ((id: any) => { if (!timers.delete(id)) realClearTimeout(id); }) as typeof clearTimeout;
    // A short list has no virtual rows
    Object.defineProperty(globalThis, 'document', {
      configurable: true, value: { getElementById: (id: string) => ({ scrollIntoView: () => { jumps.push(id); } }) },
    });
  });
  const leave = () => {
    act(() => { view?.unmount(); });
    view = undefined;
  };
  afterEach(() => {
    leave();
    [globalThis.setTimeout, globalThis.clearTimeout] = [realSetTimeout, realClearTimeout];
    if (originalDocument) Object.defineProperty(globalThis, 'document', originalDocument); else Reflect.deleteProperty(globalThis, 'document');
  });

  const lines = (count: number) => Array.from({ length: count }, (_, index) => line(index, 'Hello.'));
  /** Elements as far as the list knows them */
  const createNodeMock = ({ props }: React.ReactElement<Record<string, unknown>>) => {
    const targetWindow = {
      setTimeout: () => 0, clearTimeout() {}, requestAnimationFrame: (action: () => void) => frames.push(action), cancelAnimationFrame() {},
      // The list gives up after some seconds, and no test may depend on them
      performance: { now: () => 0 },
      ResizeObserver: class {
        constructor(private tell: (entries: unknown[]) => void) {}
        observe(element: unknown) { observers.set(element, this.tell); }
        unobserve(element: unknown) { observers.delete(element); }
        disconnect() {}
      },
    };
    const isList = String(props.className).includes('overflow-y-auto');
    const element = {
      get offsetHeight() { return isList ? height : height && heightOf(Number(props['data-index'])); },
      get clientHeight() { return height; },
      scrollHeight: 1000 * ROW, offsetWidth: 300, scrollTop: 0,
      isConnected: true, ownerDocument: { defaultView: targetWindow },
      getAttribute: (name: string) => String(props[name]),
      addEventListener: (name: string, tell: () => void) => { if (name === 'scroll') listeners.add(tell); },
      removeEventListener: (_name: string, tell: () => void) => { listeners.delete(tell); },
      scrollTo({ top }: { top: number }) {
        if (top === element.scrollTop) return;
        jumps.push(top);
        scrollTo(top);
      },
    };
    if (isList) list = element;
    return element;
  };
  /** As a browser does it, for the user and for the page */
  const scrollTo = (top: number) => {
    list.scrollTop = top;
    listeners.forEach((tell) => tell());
    view?.root.findAll(({ type, props }) => type === 'div' && String(props.className).includes('overflow-y-auto'))[0].props.onScroll?.();
  };
  const show = (count: number, shownId: string | null, heardId: string | null = null, shownTimes = 0) => act(() => {
    const element = <VirtualizedTranscriptView segments={lines(count)} shownId={shownId} shownTimes={shownTimes} heardId={heardId} disableAutoScroll />;
    if (view) view.update(element); else view = create(element, { createNodeMock });
  });
  /** The page shows the text, or something else instead */
  const resize = (next: number) => act(() => {
    height = next;
    observers.get(list)!([{}]);
  });
  const wait = () => act(() => { timers.forEach((action) => action()); timers.clear(); });
  const marked = () => view!.root.findAll(({ type, props }) => type === 'div' && props['aria-current'] === true).map(({ props }) => props.id);
  /** With this row in the middle */
  const place = (row: number) => row * ROW + ROW / 2 - WINDOW / 2;

  test('is shown once it is loaded, and marked for 3 seconds', () => {
    show(100, '230');
    show(200, '230');
    expect([jumps, marked()]).toEqual([[], []]);
    show(300, '230');
    expect([jumps, marked()]).toEqual([[place(230)], ['segment-230']]);
    // The user reads on, and the next page comes
    act(() => { scrollTo(place(232)); });
    show(400, '230');
    expect([jumps, list.scrollTop, marked()]).toEqual([[place(230)], place(232), ['segment-230']]);
    wait();
    show(500, '230');
    expect([jumps.length, marked()]).toEqual([1, []]);
  });

  test('is shown again if the user asks for it again', () => {
    show(100, '40');
    wait();
    act(() => { scrollTo(0); });
    show(100, '40');
    expect([jumps.length, marked()]).toEqual([1, []]);
    show(100, '40', null, 1);
    expect([jumps, marked()]).toEqual([[place(40), place(40)], ['segment-40']]);
  });

  test('is shown at once if it is in the first page, also in a short list', () => {
    show(100, '40');
    expect([jumps, marked()]).toEqual([[place(40)], ['segment-40']]);
    leave();
    jumps = [];
    show(5, '3');
    show(6, '3');
    expect([jumps, marked()]).toEqual([['segment-3'], ['segment-3']]);
  });

  test.each([[300, '230'], [5, '3']])('waits while the text is hidden, with %d lines', (count, id) => {
    height = 0;
    show(count, id);
    show(count + 1, id);
    expect([jumps, marked(), timers.size]).toEqual([[], [], 0]);
    resize(WINDOW);
    expect([jumps, marked()]).toEqual([[count === 5 ? 'segment-3' : place(230)], [`segment-${id}`]]);
    // Once: the user looks at the summary and comes back
    resize(0);
    resize(WINDOW);
    expect(jumps).toHaveLength(1);
  });

  test('is in the middle also if the lines have different heights', () => {
    heightOf = (row) => 30 + (row % 7) * 25;
    show(300, '230');
    let count = 0;
    while (frames.length > 0 && count < 100) {
      count += 1;
      act(() => frames.shift()!());
    }
    // It has found the place, and does not go on for ever
    expect(count).toBeLessThan(100);
    const row = view!.root.findAll(({ type, props }) => type === 'div' && props['data-index'] === 230)[0];
    const start = Number(/translateY\((.+)px\)/.exec(row.props.style.transform)![1]);
    // The lines around it are higher than was expected before they were drawn
    expect(start).not.toBe(230 * ROW);
    expect(list.scrollTop).toBe(start + (heightOf(230) - WINDOW) / 2);
    expect(marked()).toEqual(['segment-230']);
  });

  test('changes nothing if it does not exist any more', () => {
    show(100, 'gone');
    show(120, 'gone');
    expect([jumps, marked(), timers.size]).toEqual([[], [], 0]);
  });

  test('comes too late when the user has begun to scroll', () => {
    show(100, '230');
    act(() => { scrollTo(300); });
    show(300, '230');
    expect([jumps, list.scrollTop, marked()]).toEqual([[], 300, []]);
    // Another one is a new wish
    show(300, '250');
    expect([jumps, marked()]).toEqual([[place(250)], ['segment-250']]);
  });

  test('can be another one, which has its own 3 seconds', () => {
    show(300, '230');
    show(300, '20');
    expect([jumps, marked(), timers.size]).toEqual([[place(230), place(20)], ['segment-20'], 1]);
    show(300, null);
    expect([jumps.length, marked(), timers.size]).toEqual([2, [], 0]);
  });

  test('is marked beside the one that is heard', () => {
    show(100, '40', '41');
    expect(marked()).toEqual(['segment-40', 'segment-41']);
    show(100, '40', '42');
    expect(marked()).toEqual(['segment-40', 'segment-42']);
    wait();
    expect([jumps.length, marked()]).toEqual([1, ['segment-42']]);
    show(100, '40', '40');
    expect(marked()).toEqual(['segment-40']);
  });

  test('leaves no timer behind', () => {
    show(100, '40');
    expect(timers.size).toBe(1);
    leave();
    expect(timers.size).toBe(0);
  });
});
