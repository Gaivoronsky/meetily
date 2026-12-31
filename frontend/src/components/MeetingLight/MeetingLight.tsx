import React, { useEffect, useRef } from 'react';
import { aim, approach, canvasPart, framesPerSecond, nearer, OUT, type Levels, type LightMood, type LightState } from '@/lib/meetingLight';
import { useTheme } from '@/lib/theme';
import { isMotionReduced } from '@/lib/utils';
import { makeBrush, placeAcross, type Brush } from './shader';

/** It is soft, so not every point of the screen is needed */
const RESOLUTION = 0.6;
export const SILENCE: Levels = { you: 0, others: 0 };
/** How much higher the light is for a moment: when a name is found, and when the words of a recording sink into it */
const [NAME, WORDS] = [0.09, 0.1];
/** The streams do not jump after a pause, they go on from where they were */
const LONGEST_STEP = 0.1;

interface MeetingLightProps {
  mood: LightMood;
  /** How much is done, 0 to 1 */
  progress: number;
  /** Another number: a flash, for a name */
  flash?: number;
  /** Read for every picture, so that a voice does not render anything */
  levels?: React.RefObject<Levels>;
}
type Wish = MeetingLightProps & { isDay: boolean };

/** Everything that moves, at the lower edge of `around`. React only says what the light is for. */
function light(canvas: HTMLCanvasElement, around: HTMLElement) {
  let wish: Wish | null = null;
  let now: LightState = OUT;
  let day = 0;
  let phase = 3;
  let life = 0;
  /** When the mood began, and when the last picture was made. Null: with the next one */
  let began: number | null = null;
  let last: number | null = null;
  /** By how many milliseconds that one was later than wanted */
  let late = 0;
  /** The next picture, 0 if none is wanted */
  let frame = 0;
  const pointer = { x: 0, pull: 0, wantedX: 0, isOver: false };
  /** Undefined until the first light: most of the time there is none. Null without WebGL */
  let brush: Brush | null | undefined;
  /** Size of the whole light in points of the canvas */
  const whole = { width: 0, height: 0 };

  /** A strip needs only the lower part of the canvas: with each picture the window is put together anew where the canvas is */
  const cut = () => {
    const height = Math.ceil(whole.height * (brush ? canvasPart(now) : 1));
    // Exactly as high as its points, so that they stay where they are on the screen
    canvas.style.height = `${(height / whole.height) * 100}%`;
    // The same size would empty it too
    if (canvas.width !== whole.width) canvas.width = whole.width;
    if (canvas.height !== height) canvas.height = height;
  };
  const paint = () => {
    cut();
    canvas.style.background = brush ? '' : `linear-gradient(to top, #1a80fa, #29d18f ${Math.round(now.left * 60)}%, transparent ${Math.round(now.left * 130)}%)`;
    canvas.style.opacity = brush ? '' : String(now.alpha);
    brush?.paint({ ...now, whole, phase, day, pointer });
  };

  const step = (ms: number) => {
    frame = 0;
    if (!wish) return;
    const { mood, progress, levels, isDay } = wish;
    const often = framesPerSecond(mood, now);
    if (!often) {
      now = OUT;
      last = null;
      paint();
      return;
    }
    frame = requestAnimationFrame(step);
    const apart = 1000 / often;
    const passed = last === null ? apart : ms - last;
    // The screen can be faster than the light. 2 ms: its pictures do not come exactly on time
    if (passed < apart - late - 2) return;
    // The next one comes earlier by that: 24 do not fit evenly into 60, and would become 20
    late = Math.max(0, passed - apart + late) % apart;
    if (last === null) day = Number(isDay);
    const seconds = Math.max(0, ms - (last ?? ms)) / 1000;
    last = ms;
    began ??= ms;
    life += Math.min(seconds, LONGEST_STEP);
    phase += Math.min(seconds, LONGEST_STEP) * now.flow;
    now = approach(now, aim(mood, progress, levels?.current ?? SILENCE, (ms - began) / 1000, life), seconds);
    day = nearer(day, Number(isDay), 6, seconds);
    pointer.pull = nearer(pointer.pull, pointer.isOver && mood !== 'voice' ? 1 : 0, 3, seconds);
    pointer.x = nearer(pointer.x, pointer.wantedX, 5, seconds);
    paint();
  };

  const rest = () => {
    cancelAnimationFrame(frame);
    frame = 0;
  };
  /** Makes one picture where nothing moves. Such a light does not follow a voice, and does not fill the window at once */
  const standStill = ({ mood, progress, isDay }: Wish) => {
    rest();
    last = null;
    day = Number(isDay);
    pointer.pull = 0;
    now = mood === 'rise' ? { ...now, kick: 0 } : approach(now, aim(mood, progress, SILENCE, 0, 0), Infinity);
    paint();
  };
  const isVisible = () => document.visibilityState === 'visible';
  const wake = () => {
    if (!wish || !isVisible()) return rest();
    if (brush === undefined) {
      if (wish.mood === 'off') return;
      brush = makeBrush(canvas);
    }
    if (!brush || isMotionReduced()) standStill(wish);
    else frame ||= requestAnimationFrame(step);
  };

  const fit = () => {
    const [width, height] = [around.clientWidth, around.clientHeight].map((size) => Math.max(2, Math.round(size * RESOLUTION)));
    if (whole.width === width && whole.height === height) return;
    Object.assign(whole, { width, height });
    // This empties the canvas, so it is painted before anybody sees that
    cut();
    if (brush && isVisible()) paint();
  };
  const sizes = new ResizeObserver(fit);
  fit();
  sizes.observe(around);

  const listening = new AbortController();
  const { signal } = listening;
  document.addEventListener('visibilitychange', wake, { signal });
  canvas.addEventListener('webglcontextlost', (event) => {
    // Without this it would not come back. Until then there is the gradient
    event.preventDefault();
    brush = null;
    wake();
  }, { signal });
  canvas.addEventListener('webglcontextrestored', () => {
    brush = makeBrush(canvas);
    wake();
  }, { signal });
  window.addEventListener('pointermove', ({ clientX }) => {
    if (!frame) return;
    const { left, width, height } = around.getBoundingClientRect();
    pointer.isOver = clientX >= left;
    pointer.wantedX = placeAcross((clientX - left) / width, width, height);
  }, { signal });
  document.documentElement.addEventListener('pointerleave', () => { pointer.isOver = false; }, { signal });

  return {
    show(next: Wish) {
      if (next.mood !== wish?.mood) began = null;
      if (wish && next.flash !== wish.flash) now = { ...now, kick: NAME };
      if (wish?.mood === 'voice' && next.mood === 'write') now = { ...now, kick: WORDS };
      wish = next;
      wake();
    },
    end() {
      listening.abort();
      sizes.disconnect();
      rest();
      brush?.end();
    },
  };
}

/** Light at the lower edge that shows how the work on a meeting goes. It covers the element around it, below its content. */
export function MeetingLight({ mood, progress, flash, levels }: MeetingLightProps) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const shown = useRef<ReturnType<typeof light> | null>(null);
  const isDay = useTheme() === 'light';

  useEffect(() => {
    if (!canvas.current?.parentElement) return;
    shown.current = light(canvas.current, canvas.current.parentElement);
    return () => shown.current?.end();
  }, []);
  useEffect(() => { shown.current?.show({ mood, progress, flash, levels, isDay }); }, [mood, progress, flash, levels, isDay]);

  return <canvas ref={canvas} aria-hidden="true" className="pointer-events-none absolute inset-x-0 bottom-0 h-full w-full" />;
}
