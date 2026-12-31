// What the light under a meeting does, as numbers: how high it is, how it moves, how often it is drawn.
// components/MeetingLight draws it.

export type LightMood = 'off' | 'voice' | 'write' | 'voices' | 'summary' | 'strip' | 'rise' | 'fade';

/** How long the light needs to fill the window. Nothing waits longer for it */
export const RISE_SECONDS = 1.35;

/** How loud each side is, 0 to 1 */
export interface Levels { you: number; others: number }

export interface LightState {
  /** Heights of the stream of the user and of that of the others. At 1 a stream fills the window */
  left: number;
  right: number;
  /** How far the streams are apart, how rough they are, and how much they speak in turn */
  split: number;
  rip: number;
  talk: number;
  /** How fast they move */
  flow: number;
  alpha: number;
  /** A flash: for a moment both streams are higher by this */
  kick: number;
}

/** It has gone out. The next light begins from here, from below */
export const OUT: LightState = { left: 0.01, right: 0.01, split: 0.3, rip: 0.6, talk: 0, flow: 0.6, alpha: 0, kick: 0 };

/** Nobody can see less than this */
const UNSEEN = 0.004;
const FULL = 1.75;
/** At the end the light steps back for so many seconds before it rises */
const BACK_SECONDS = 0.3;
const BACK_HEIGHT = 0.16;
/** Of a flash. Everything else has the rate of its mood */
const KICK_RATE = 1.6;
/** A light that is higher above its place than this is still on its way down */
const SINKING = 0.1;

/** 0 to 1, also if it is not a number */
const part = (value: number) => (value > 0 ? Math.min(1, value) : 0);

/** Where the light goes: `since` are the seconds in this mood, `t` those of its life, `progress` 0..1 */
export function aim(mood: LightMood, progress: number, levels: Levels, since: number, t: number): LightState & { rate: number } {
  const breath = 0.5 + 0.5 * Math.sin(t * 0.9);
  const both = (height: number) => ({ left: height, right: height, kick: 0 });
  const done = 0.13 + 0.3 * part(progress);
  const side = (level: number) => 0.012 + 0.028 * part(level);
  switch (mood) {
    case 'voice':
      return { ...both(0), left: side(levels.you), right: side(levels.others), split: 0.5, rip: 0.5, talk: 0, flow: 0.7, alpha: 0.85, rate: 6 };
    case 'write':
      return { ...both(done + breath * 0.02), split: 0.45, rip: 1.15, talk: 0, flow: 1.15, alpha: 1, rate: 1.9 };
    case 'voices':
      return { ...both(done + breath * 0.015), split: 0.35, rip: 0.5, talk: 1, flow: 0.95, alpha: 1, rate: 1.9 };
    case 'summary':
      return { ...both(done + breath * 0.05), split: 0.12, rip: 0.12, talk: 0, flow: 0.5, alpha: 1, rate: 1.9 };
    case 'strip':
      return { ...both(0.035 + breath * 0.02), split: 0.5, rip: 0.3, talk: 0.3, flow: 0.5, alpha: 0.9, rate: 2 };
    case 'rise': {
      const up = part((since - BACK_SECONDS) / (RISE_SECONDS - BACK_SECONDS));
      const eased = up * up * (3 - 2 * up);
      return { ...both(BACK_HEIGHT + (FULL - BACK_HEIGHT) * eased), split: 0.1, rip: 0, talk: 0, flow: 0.6 + eased, alpha: 1, rate: 7 };
    }
    case 'fade':
      return { ...both(FULL), split: 0.1, rip: 0, talk: 0, flow: 0.6, alpha: 0, rate: 1.9 };
    case 'off':
      return { ...OUT, rate: 4 };
  }
}

/** Closer to `to`, and exactly there after a long time */
export const nearer = (now: number, to: number, rate: number, seconds: number) => to + (now - to) * Math.exp(-rate * seconds);

/** One step on the way there. Never beyond it, also after a long pause between two frames */
export function approach(now: LightState, to: LightState & { rate: number }, seconds: number): LightState {
  const step = (key: keyof LightState) => nearer(now[key], to[key], key === 'kick' ? KICK_RATE : to.rate, seconds);
  const [left, right, alpha] = [step('left'), step('right'), step('alpha')];
  // A light that goes out fills the window. If the next one begins then, it would flare up behind the whole page
  const isSinking = Math.max(left - to.left, right - to.right) > SINKING;
  return {
    left, right, split: step('split'), rip: step('rip'),
    talk: step('talk'), flow: step('flow'), alpha: isSinking ? Math.min(now.alpha, alpha) : alpha, kick: step('kick'),
  };
}

/** How often it is drawn, 0 if there is nothing to see */
export function framesPerSecond(mood: LightMood, now: LightState): 0 | 24 | 60 {
  if ((mood === 'off' || mood === 'fade') && now.alpha < UNSEEN) return 0;
  return mood === 'voice' || mood === 'strip' ? 24 : 60;
}

/** Part of the height, from below, that has to be drawn */
export function litPart(now: LightState): number {
  const level = Math.max(now.left, now.right) + now.kick;
  // The most that `crest` in shader.ts can make out of a level, in a window up to three times as wide as high, and the
  // soft edge above it
  const crest = level * (2.35 + 0.42 * now.split + 1.24 * now.talk) + now.rip * 0.034 * (0.5 + level * 2);
  return Math.min(1, crest + 1.6 * (0.035 + level * 0.3));
}

/** The strip is never higher than this, also with the loudest voice */
const LOW = 0.3;

/** Part of the height, from below, that the canvas covers. Only two, because another size empties it */
export const canvasPart = (now: LightState) => (litPart(now) <= LOW ? LOW : 1);
