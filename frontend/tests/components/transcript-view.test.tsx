import React from 'react';
import { expect, test } from 'bun:test';
import { act, create, type ReactTestInstance } from 'react-test-renderer';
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
    speakers: [{ key: 'spk_0', name: 'Anna', seconds: 9 }],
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
