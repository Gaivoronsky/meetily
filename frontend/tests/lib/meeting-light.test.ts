import { expect, test } from 'bun:test';
import { aim, approach, canvasPart, framesPerSecond, litPart, OUT, RISE_SECONDS, type Levels, type LightMood, type LightState } from '../../src/lib/meetingLight';

const quiet: Levels = { you: 0, others: 0 };
const loud: Levels = { you: 1, others: 1 };
/** Where the light comes to rest */
const settled = (mood: LightMood, progress = 0, levels = quiet, since = 60) => approach(OUT, aim(mood, progress, levels, since, 0), Infinity);
const keys = Object.keys(OUT) as (keyof LightState)[];

test('a step goes towards the aim, and never beyond it', () => {
  const now: LightState = { left: 0.4, right: 0, split: 0.9, rip: 0, talk: 1, flow: 0.2, alpha: 0, kick: 0.09 };
  const to = aim('voices', 0.5, quiet, 1, 1);
  for (const seconds of [0.016, 0.5, 10, 3600]) {
    const next = approach(now, to, seconds);
    for (const key of keys) {
      const [low, high] = [Math.min(now[key], to[key]), Math.max(now[key], to[key])];
      expect(next[key]).toBeGreaterThanOrEqual(low);
      expect(next[key]).toBeLessThanOrEqual(high);
    }
  }
  expect(approach(now, to, 0).left).toBeCloseTo(now.left, 10);
  expect(approach(now, to, 3600).left).toBe(to.left);
  // Two short steps are one long step, so the light does not depend on how often it is drawn
  expect(approach(approach(now, to, 0.1), to, 0.2).left).toBeCloseTo(approach(now, to, 0.3).left, 10);
});

test('a light gets brighter only when it is no longer far above its place', () => {
  // It was going out over the whole window
  const high: LightState = { ...OUT, left: 1.74, right: 1.74, alpha: 0.06 };
  const to = aim('strip', 0, quiet, 0, 0);
  const next = approach(high, to, 0.3);
  expect(next.left).toBeLessThan(1.2);
  expect(next.alpha).toBe(high.alpha);
  // It still gets darker
  expect(approach({ ...high, alpha: 1 }, to, 0.3).alpha).toBeLessThan(1);
  // It is down again, here after a long pause between two frames
  expect(approach({ ...high, left: 0.1, right: 0.1 }, to, 0.3).alpha).toBeGreaterThan(0.4);
  expect(approach(high, to, 60).alpha).toBeCloseTo(to.alpha, 10);
});

test('the light rises with the progress, whatever is done', () => {
  for (const mood of ['write', 'voices', 'summary'] as const) {
    const height = (progress: number) => aim(mood, progress, quiet, 3, 3).left;
    expect(height(0)).toBeGreaterThanOrEqual(0.13);
    expect(height(0.5)).toBeCloseTo(height(0) + 0.15, 10);
    expect(height(1)).toBeCloseTo(height(0) + 0.3, 10);
    // More than everything cannot be done
    expect(height(7)).toBe(height(1));
    expect(height(NaN)).toBe(height(0));
  }
});

test('the same question has the same answer, and both sides are as high unless somebody speaks', () => {
  for (const mood of ['off', 'voice', 'write', 'voices', 'summary', 'strip', 'rise', 'fade'] as const) {
    const to = aim(mood, 0.4, quiet, 0.7, 12);
    expect(aim(mood, 0.4, { ...quiet }, 0.7, 12)).toEqual(to);
    expect(to.left).toBe(to.right);
  }
});

test('during a recording only the side that speaks rises', () => {
  const height = (levels: Levels) => { const { left, right } = aim('voice', 0, levels, 5, 5); return { left, right }; };
  const silence = height(quiet);
  expect(silence.left).toBeCloseTo(0.012, 10);
  expect(height({ you: 0.6, others: 0 }).left).toBeGreaterThan(0.025);
  expect(height({ you: 0.6, others: 0 }).right).toBe(silence.right);
  expect(height({ you: 0, others: 0.6 })).toEqual({ left: silence.left, right: height({ you: 0.6, others: 0 }).left });
  // A thin strip, also with the loudest voice
  expect(height(loud).left).toBeCloseTo(0.04, 10);
  expect(height({ you: 9, others: -9 })).toEqual({ left: height(loud).left, right: silence.right });
});

test('at the end it steps back, fills the window in time, and goes out', () => {
  const height = (since: number) => aim('rise', 1, quiet, since, 0).left;
  expect(height(0)).toBeLessThan(aim('summary', 0.95, quiet, 9, 0).left);
  expect(height(0.2)).toBe(height(0));
  expect(height(1)).toBeGreaterThan(height(0.6));
  expect(height(RISE_SECONDS)).toBeCloseTo(1.75, 10);
  expect(height(60)).toBeCloseTo(1.75, 10);
  // It does not sink while it goes out
  expect(aim('fade', 1, quiet, 0, 0)).toMatchObject({ left: height(RISE_SECONDS), alpha: 0, rate: 1.9 });
});

test('it is drawn only as often as it has to be', () => {
  expect(framesPerSecond('off', OUT)).toBe(0);
  expect(framesPerSecond('off', { ...OUT, alpha: 0.0039 })).toBe(0);
  // It still goes out
  expect(framesPerSecond('off', { ...OUT, alpha: 0.5 })).toBe(60);
  expect(framesPerSecond('fade', { ...OUT, alpha: 0.5 })).toBe(60);
  expect(framesPerSecond('fade', OUT)).toBe(0);
  for (const mood of ['voice', 'strip'] as const) expect(framesPerSecond(mood, OUT)).toBe(24);
  for (const mood of ['write', 'voices', 'summary', 'rise'] as const) expect(framesPerSecond(mood, OUT)).toBe(60);
});

test('only the part of the canvas that has light is drawn', () => {
  expect(litPart(settled('voice', 0, loud))).toBeLessThan(0.2);
  expect(litPart(settled('voice'))).toBeLessThan(litPart(settled('voice', 0, { you: 0, others: 1 })));
  expect(litPart(settled('strip'))).toBeLessThan(0.35);
  expect(litPart(settled('rise'))).toBe(1);
  // A flash needs room too
  const writing = settled('write');
  expect(litPart({ ...writing, kick: 0.09 })).toBeGreaterThan(litPart(writing));
});

test('the canvas is low during a recording and below an open meeting, and has one height while something is processed', () => {
  // Also when the strip is at its highest
  const strip = approach(OUT, aim('strip', 0, quiet, 9, Math.PI / 1.8), Infinity);
  for (const low of [OUT, settled('voice'), settled('voice', 0, loud), strip]) {
    expect(canvasPart(low)).toBe(0.3);
    expect(litPart(low)).toBeLessThan(0.3);
  }
  // From the lowest one on, so that it does not change with every breath
  for (const mood of ['write', 'voices', 'summary', 'rise', 'fade'] as const) expect(canvasPart(settled(mood))).toBe(1);
  // The words that sink need the room at once
  expect(canvasPart({ ...settled('voice'), kick: 0.1 })).toBe(1);
});
