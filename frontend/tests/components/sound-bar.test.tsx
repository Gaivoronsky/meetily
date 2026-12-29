import React from 'react';
import { afterAll, beforeAll, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { fit, SoundBar, Wave } from '../../src/components/shared/SoundBar';

const original = globalThis.ResizeObserver;
beforeAll(() => { globalThis.ResizeObserver = class { observe() {} disconnect() {} } as any; });
afterAll(() => { globalThis.ResizeObserver = original; });

const onSeek = mock((_second: number) => {});
async function show(props: Partial<React.ComponentProps<typeof Wave>> = {}, clientWidth = 90) {
  let view!: ReactTestRenderer;
  await act(async () => {
    view = create(<Wave peaks={[0, 1]} seconds={600} position={60} look="box" onSeek={onSeek} {...props} />, { createNodeMock: () => ({ clientWidth }) });
  });
  const slider = () => view.root.findByProps({ role: 'slider' });
  return { slider, lines: () => view.root.findAll(({ props }) => props.style?.height !== undefined).map(({ props }) => props.style.height) };
}

test('every line has the loudest value of its part, also if there are more lines than values', () => {
  expect(fit([1, 5, 2, 3, 9, 0], 3)).toEqual([5, 3, 9]);
  expect(fit([1, 5, 2, 3, 9], 2)).toEqual([5, 9]);
  expect(fit([1, 2], 4)).toEqual([1, 1, 2, 2]);
  expect(fit([], 3)).toEqual([0, 0, 0]);
  expect(fit([1], 0)).toEqual([]);
});

test('the wave has as many lines as there is room for, and short ones until it is known', async () => {
  // Drawn twice: what was heard lies over the rest
  expect((await show({}, 12)).lines()).toEqual([4, 4, 18, 18, 4, 4, 18, 18]);
  expect((await show({ peaks: null }, 12)).lines()).toEqual(Array(8).fill(4));
  expect((await show({ look: 'pill' }, 168)).lines()).toHaveLength(2 * 56);
});

test('the keys move the place, and a screen reader learns where it is', async () => {
  const { slider } = await show();
  expect(slider().props).toMatchObject({ 'aria-valuemin': 0, 'aria-valuemax': 600, 'aria-valuenow': 60, 'aria-valuetext': '01:00 of 10:00', tabIndex: 0 });
  onSeek.mockClear();
  const preventDefault = mock(() => {});
  const keys = ['ArrowLeft', 'ArrowRight', 'ArrowDown', 'ArrowUp', 'PageDown', 'PageUp', 'Home', 'End'];
  keys.forEach((key) => slider().props.onKeyDown({ key, preventDefault }));
  expect(onSeek.mock.calls.map(([second]) => second)).toEqual([55, 65, 55, 65, 30, 90, 0, 600]);
  slider().props.onKeyDown({ key: 'Tab', preventDefault });
  expect(preventDefault).toHaveBeenCalledTimes(keys.length);
  // Never before the start
  onSeek.mockClear();
  (await show({ position: 2 })).slider().props.onKeyDown({ key: 'ArrowLeft', preventDefault });
  expect(onSeek).toHaveBeenCalledWith(0);
});

test('a drag follows the pointer until it is released, and only with the main button', async () => {
  const { slider } = await show();
  onSeek.mockClear();
  const at = (clientX: number, button = 0) => ({ button, pointerId: 1, clientX, currentTarget: { getBoundingClientRect: () => ({ left: 10, width: 100 }), setPointerCapture() {} } });
  const { onPointerDown, onPointerMove, onPointerUp } = slider().props;
  onPointerDown(at(60, 2));
  onPointerMove(at(70));
  expect(onSeek).not.toHaveBeenCalled();
  onPointerDown(at(60));
  onPointerMove(at(85));
  onPointerMove(at(500));
  onPointerUp();
  onPointerMove(at(20));
  expect(onSeek.mock.calls.map(([second]) => second)).toEqual([300, 450, 600]);
});

test('before it plays, the time is the length', async () => {
  const player = { error: null, isLoading: false, isPlaying: false, position: 0, seconds: 3725, toggle() {}, seek() {}, audio: { ref: React.createRef<HTMLAudioElement>(), onPlay() {}, onPause() {}, onEnded() {} } };
  const time = async (change: object) => {
    let view!: ReactTestRenderer;
    await act(async () => { view = create(<SoundBar player={{ ...player, ...change }} peaks={null} look="pill" />); });
    return view.root.findAll(({ props }) => props.style?.minWidth)[0].props;
  };
  expect(await time({})).toMatchObject({ children: '1:02:05', style: { minWidth: '7ch' } });
  expect((await time({ position: 65 })).children).toBe('01:05');
  expect((await time({ isPlaying: true })).children).toBe('00:00');
});
