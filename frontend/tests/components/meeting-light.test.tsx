import React from 'react';
import { afterEach, beforeEach, expect, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { MeetingLight } from '../../src/components/MeetingLight/MeetingLight';
import { RISE_SECONDS } from '../../src/lib/meetingLight';

/** A context of WebGL that only counts */
function fakeGl() {
  const uniforms: Record<string, number> = {};
  const pairs: Record<string, number[]> = {};
  const scissors: number[][] = [];
  const counts = { draws: 0, programs: 0, lost: 0 };
  const known: Record<string, unknown> = {
    getProgramParameter: () => !isBroken,
    getProgramInfoLog: () => 'made up',
    getUniformLocation: (_program: unknown, name: string) => name,
    uniform1f: (name: string, value: number) => { uniforms[name] = value; },
    uniform2f: (name: string, ...pair: number[]) => { pairs[name] = pair; },
    scissor: (...box: number[]) => { scissors.push(box); },
    createProgram: () => { counts.programs += 1; return {}; },
    drawArrays: () => { counts.draws += 1; canvas.isEmpty = false; },
    getExtension: (name: string) => (name === 'WEBGL_lose_context' ? { loseContext: () => { counts.lost += 1; } } : null),
  };
  const gl = new Proxy(known, { get: (target, name: string) => target[name] ?? (() => ({})) });
  return { gl, uniforms, pairs, scissors, counts };
}

let gl: ReturnType<typeof fakeGl> | null;
let isBroken: boolean;
let isReduced: boolean;
/** Another size empties it, as in a browser */
let canvas: EventTarget & { width: number; height: number; isEmpty: boolean; parentElement: object; style: Record<string, string>; contexts: number };
/** What it lies in */
let around: { clientWidth: number; clientHeight: number; getBoundingClientRect: () => object };
let page: EventTarget & { visibilityState: string; documentElement: EventTarget };
let frames: Map<number, (ms: number) => void>;
let resized: () => void;
let theme: string | null;
let time: number;
let view: ReactTestRenderer | null;

const globals: Record<string, () => unknown> = {
  window: () => Object.assign(new EventTarget(), { matchMedia: (query: string) => ({ matches: query.includes('reduced-motion') && isReduced }) }),
  document: () => page,
  localStorage: () => ({ getItem: () => theme }),
  ResizeObserver: () => class { constructor(look: () => void) { resized = look; } observe() {} disconnect() { resized = () => {}; } },
  requestAnimationFrame: () => (next: (ms: number) => void) => { const id = Math.max(0, ...frames.keys()) + 1; frames.set(id, next); return id; },
  cancelAnimationFrame: () => (id: number) => { frames.delete(id); },
};
const originals = Object.keys(globals).map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const);

beforeEach(() => {
  gl = fakeGl();
  isBroken = false;
  isReduced = false;
  theme = 'dark';
  time = 1000;
  frames = new Map();
  resized = () => {};
  page = Object.assign(new EventTarget(), { visibilityState: 'visible', documentElement: new EventTarget() });
  around = {
    clientWidth: 1000, clientHeight: 700,
    getBoundingClientRect: () => ({ left: 0, top: 0, right: 1000, bottom: 700, width: 1000, height: 700 }),
  };
  canvas = Object.assign(new EventTarget(), {
    width: 0, height: 0, isEmpty: true, parentElement: around, style: {}, contexts: 0,
    getContext: () => { canvas.contexts += 1; return gl?.gl ?? null; },
  });
  for (const [side, first] of [['width', 300], ['height', 150]] as const) {
    let size: number = first;
    Object.defineProperty(canvas, side, { get: () => size, set: (next: number) => { size = next; canvas.isEmpty = true; } });
  }
  Object.entries(globals).forEach(([name, value]) => Object.defineProperty(globalThis, name, { configurable: true, writable: true, value: value() }));
});
afterEach(async () => {
  await leave();
  originals.forEach(([name, original]) => {
    if (original) Object.defineProperty(globalThis, name, original); else Reflect.deleteProperty(globalThis, name);
  });
});

const show = (props: Partial<React.ComponentProps<typeof MeetingLight>> = {}) => act(async () => {
  const light = <MeetingLight mood="write" progress={0} {...props} />;
  if (view) view.update(light); else view = create(light, { createNodeMock: () => canvas });
});
const leave = async () => {
  const last = view;
  view = null;
  await act(async () => { last?.unmount(); });
};
/** The browser draws `count` times, every `ms` */
const run = (count: number, ms = 1000 / 60) => {
  for (let index = 0; index < count; index++) {
    time += ms;
    const due = [...frames.values()];
    frames.clear();
    due.forEach((next) => next(time));
  }
};
const turn = (visibilityState: string) => { page.visibilityState = visibilityState; page.dispatchEvent(new Event('visibilitychange')); };

test('the light is below everything, and nobody can click or hear it', async () => {
  await show();
  const { className, ...props } = view!.root.findByType('canvas').props;
  expect(props['aria-hidden']).toBe('true');
  for (const name of ['absolute', 'inset-x-0', 'bottom-0', 'pointer-events-none']) expect(className.split(' ')).toContain(name);
});

test('it is drawn 60 times a second while something is processed, and 24 times as a strip', async () => {
  await show();
  // Of a screen that is twice as fast
  run(240, 1000 / 120);
  expect(gl!.counts.draws).toBeGreaterThan(110);
  expect(gl!.counts.draws).toBeLessThanOrEqual(121);
  // Two seconds each. They do not fit evenly into the pictures of every screen
  for (const mood of ['voice', 'strip'] as const) {
    for (const screen of [60, 120]) {
      await show({ mood });
      const before = gl!.counts.draws;
      run(screen * 2, 1000 / screen);
      expect(gl!.counts.draws - before).toBeGreaterThanOrEqual(47);
      expect(gl!.counts.draws - before).toBeLessThanOrEqual(49);
    }
  }
});

test('a point is larger than one of the screen, and during a recording there is only the lower part of the canvas', async () => {
  await show({ mood: 'voice', levels: { current: { you: 1, others: 0 } } });
  run(120);
  expect([canvas.width, canvas.height, canvas.style.height]).toEqual([600, 126, '30%']);
  // The shader still counts from the size of the window
  expect(gl!.pairs.R).toEqual([600, 420]);
  const [x, y, width, height] = gl!.scissors.at(-1)!;
  expect([x, y, width]).toEqual([0, 0, 600]);
  expect(height).toBeGreaterThan(20);
  expect(height).toBeLessThan(126);
  // The side that speaks is higher
  expect(gl!.uniforms.left).toBeGreaterThan(gl!.uniforms.right);

  // Another size is drawn at once, because it has emptied the canvas
  const before = gl!.counts.draws;
  around.clientWidth = 500;
  resized();
  expect(canvas.width).toBe(300);
  expect(gl!.counts.draws).toBe(before + 1);
  resized();
  expect(gl!.counts.draws).toBe(before + 1);
  // Here the canvas has as many points as before, but another place in the window
  around.clientHeight = 697;
  resized();
  expect([canvas.height, canvas.style.height]).toEqual([126, `${(126 / 418) * 100}%`]);
  expect(gl!.pairs.R).toEqual([300, 418]);
  expect(gl!.counts.draws).toBe(before + 2);
});

test('the canvas gets another height without a jump', async () => {
  await show({ mood: 'voice' });
  // Its first picture is dark
  run(4);
  const heights: number[] = [];
  for (const mood of ['voice', 'write', 'rise', 'fade', 'strip', 'off'] as const) {
    await show({ mood });
    for (let index = 0; index < 90; index++) {
      run(1);
      expect(canvas.isEmpty).toBe(false);
      // A point has always the same size on the screen, and the same place in the light
      expect(canvas.height / parseFloat(canvas.style.height)).toBeCloseTo(420 / 100, 10);
      expect(gl!.pairs.R).toEqual([600, 420]);
      if (heights.at(-1) !== canvas.height) heights.push(canvas.height);
    }
  }
  expect(heights).toEqual([126, 420, 126]);
});

test('nothing is drawn while there is nothing to see, and WebGL waits until it is needed', async () => {
  await show({ mood: 'off' });
  run(3);
  expect(canvas.contexts).toBe(0);
  expect(frames.size).toBe(0);
  await show({ mood: 'summary', progress: 0.9 });
  run(240);
  expect(gl!.uniforms.alpha).toBeGreaterThan(0.9);
  await show({ mood: 'off' });
  expect(frames.size).toBe(1);
  run(240);
  expect(frames.size).toBe(0);
  // The next light begins from below
  await show({ mood: 'write' });
  run(2);
  expect(gl!.uniforms.left).toBeLessThan(0.03);
});

test('a hidden window asks for no frame, and a visible one goes on where the light would be', async () => {
  await show();
  run(10);
  turn('hidden');
  expect(frames.size).toBe(0);
  const { draws } = gl!.counts;
  await show({ progress: 1 });
  around.clientWidth = 500;
  resized();
  expect(canvas.width).toBe(300);
  expect(gl!.counts.draws).toBe(draws);
  expect(frames.size).toBe(0);
  time += 60_000;
  turn('visible');
  run(1);
  expect(gl!.counts.draws).toBe(draws + 1);
  expect(gl!.uniforms.left).toBeGreaterThan(0.42);
  expect(frames.size).toBe(1);
});

test('a new number is a flash that goes away', async () => {
  await show({ flash: 0 });
  run(300);
  const calm = gl!.uniforms.left;
  await show({ flash: 1 });
  run(1);
  expect(gl!.uniforms.left).toBeGreaterThan(calm + 0.07);
  await show({ flash: 1, progress: 0.001 });
  run(600);
  expect(gl!.uniforms.left).toBeLessThan(calm + 0.03);
});

test('the words of a recording that has ended are a flash too', async () => {
  await show({ mood: 'voice' });
  run(60);
  const silent = gl!.uniforms.left;
  await show({ mood: 'write' });
  run(2);
  expect(gl!.uniforms.left).toBeGreaterThan(silent + 0.08);
});

test('at the end it steps back first, also after minutes of work, and fills the window in time', async () => {
  await show({ mood: 'summary', progress: 0.95 });
  run(600);
  const { left } = gl!.uniforms;
  await show({ mood: 'rise', progress: 1 });
  run(18);
  expect(gl!.uniforms.left).toBeLessThan(left - 0.1);
  run(Math.ceil((RISE_SECONDS - 0.3) * 60));
  expect(gl!.uniforms.left).toBeGreaterThan(1.45);
});

test('a light that begins while the last one goes out does not flare up over the whole window', async () => {
  for (const mood of ['strip', 'voice', 'write', 'summary'] as const) {
    await show({ mood: 'rise' });
    run(90);
    await show({ mood: 'fade' });
    run(90);
    let { left, alpha } = gl!.uniforms;
    expect(left).toBeGreaterThan(1.5);
    expect(alpha).toBeLessThan(0.1);
    await show({ mood });
    for (let index = 0; index < 240; index++) {
      const before = alpha;
      run(1);
      ({ left, alpha } = gl!.uniforms);
      if (left > 0.3) expect(alpha).toBeLessThanOrEqual(before);
    }
    // But it does come
    expect(left).toBeLessThan(0.2);
    expect(alpha).toBeGreaterThan(0.8);
    await leave();
  }
});

test('the light has the theme from the beginning, and goes over to another one', async () => {
  theme = 'light';
  await show();
  run(2);
  expect(gl!.uniforms.day).toBe(1);
  theme = 'dark';
  await show();
  run(2);
  expect(gl!.uniforms.day).toBeGreaterThan(0.5);
  expect(gl!.uniforms.day).toBeLessThan(1);
  run(120);
  expect(gl!.uniforms.day).toBeLessThan(0.01);
});

test('the light leans to the pointer while something is processed', async () => {
  // The strip has a low canvas, and leans to the same place
  for (const mood of ['write', 'strip'] as const) {
    await show({ mood });
    run(2);
    expect(gl!.pairs.M[1]).toBeLessThan(0.05);
    window.dispatchEvent(Object.assign(new Event('pointermove'), { clientX: 700, clientY: 600 }));
    run(180);
    expect(gl!.pairs.M[0]).toBeCloseTo(0.2 * (1000 / 700) * 1.25, 3);
    expect(gl!.pairs.M[1]).toBeGreaterThan(0.8);
    page.documentElement.dispatchEvent(new Event('pointerleave'));
    run(180);
    expect(gl!.pairs.M[1]).toBeLessThan(0.05);
  }
});

test('with less motion it stands still, and is drawn once for each change', async () => {
  isReduced = true;
  const levels = { current: { you: 1, others: 1 } };
  await show({ mood: 'voices', progress: 0.5, levels });
  expect(gl!.counts.draws).toBe(1);
  expect(frames.size).toBe(0);
  const { left } = gl!.uniforms;
  expect(left).toBeCloseTo(0.2875, 3);
  await show({ mood: 'voices', progress: 0.5, levels });
  expect(gl!.counts.draws).toBe(1);
  await show({ mood: 'voices', progress: 0.9, levels });
  expect(gl!.counts.draws).toBe(2);
  const { left: high } = gl!.uniforms;
  expect(high).toBeCloseTo(left + 0.12, 3);
  // No flash, and the window is not filled at once
  await show({ mood: 'voices', progress: 0.9, flash: 1, levels });
  await show({ mood: 'rise', progress: 0.9, flash: 1, levels });
  expect(gl!.counts.draws).toBe(4);
  expect(gl!.uniforms.left).toBe(high);
  await show({ mood: 'voice', progress: 0.9, flash: 1, levels });
  expect(gl!.uniforms.left).toBeLessThan(0.02);
  expect(frames.size).toBe(0);
});

test('without WebGL there is a gradient, and no error', async () => {
  for (const isMissing of [true, false]) {
    isBroken = !isMissing;
    gl = isMissing ? null : fakeGl();
    canvas.style = {};
    await show({ mood: 'write', progress: 0.5 });
    expect(canvas.style.background).toContain('linear-gradient');
    expect(canvas.style).toMatchObject({ opacity: '1', height: '100%' });
    // It does not move, so it needs no frames
    expect(frames.size).toBe(0);
    await show({ mood: 'off', progress: 0.5 });
    expect(canvas.style.opacity).toBe('0');
    await leave();
  }
});

test('a lost context comes back', async () => {
  await show({ progress: 0.5 });
  run(60);
  const lost = new Event('webglcontextlost', { cancelable: true });
  canvas.dispatchEvent(lost);
  // Without this the browser would not give it back
  expect(lost.defaultPrevented).toBe(true);
  expect(frames.size).toBe(0);
  // Its parts are parts of the whole window
  expect(canvas.style).toMatchObject({ background: expect.stringContaining('linear-gradient'), height: '100%' });
  const { draws, programs } = gl!.counts;
  canvas.dispatchEvent(new Event('webglcontextrestored'));
  expect(gl!.counts.programs).toBe(programs + 1);
  run(3);
  expect(canvas.style).toMatchObject({ background: '', opacity: '' });
  expect(gl!.counts.draws).toBeGreaterThan(draws);
});

test('it ends with its page', async () => {
  await show();
  run(3);
  await leave();
  expect(frames.size).toBe(0);
  expect(gl!.counts.lost).toBe(1);
  turn('hidden');
  turn('visible');
  canvas.dispatchEvent(new Event('webglcontextrestored'));
  window.dispatchEvent(Object.assign(new Event('pointermove'), { clientX: 1, clientY: 1 }));
  expect(frames.size).toBe(0);
});
