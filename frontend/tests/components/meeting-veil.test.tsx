import React, { useEffect, useLayoutEffect } from 'react';
import { afterAll, afterEach, beforeEach, describe, expect, jest, mock, test } from 'bun:test';
import { act, create, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';
import type { MeetingStage } from '../../src/contexts/MeetingStageContext';
import type { Levels } from '../../src/lib/meetingLight';
import type { SpeakerJob, SpeakerJobStatus } from '../../src/lib/speakerQueue';

const paths = ['../../src/components/MeetingLight/MeetingLight', '../../src/lib/recordingLevels'];
const originals = await Promise.all(paths.map(async (path) => ({ ...await import(path) })));
afterAll(() => { paths.forEach((path, index) => mock.module(path, () => originals[index])); });
/** What the light gets, and who hears the voices for it */
let light: { mood: string; progress: number; flash?: number; levels: { current: Levels } };
let tellLevels: ((levels: Levels) => void) | null = null;
let fallSilent: () => void;
mock.module(paths[0], () => ({ ...originals[0], MeetingLight: (props: typeof light) => { light = props; return <canvas />; } }));
mock.module(paths[1], () => ({ ...originals[1], watchLevels: (listener: (levels: Levels) => void, onSilence: () => void) => {
  [tellLevels, fallSilent] = [listener, onSilence];
  return () => { tellLevels = null; };
} }));
const { MeetingStageContext, useMeetingStage } = await import('../../src/contexts/MeetingStageContext');
const { SpeakerQueueContext } = await import('../../src/contexts/SpeakerQueueContext');
const { Stage } = await import('../../src/components/MeetingLight/Stage');
const { SpeakerQueue, whatHappens, withCompany } = await import('../../src/lib/speakerQueue');

const showText = mock(() => {});
const NOTHING: MeetingStage = {
  mood: 'off', progress: 0, flash: 0, veil: null, isRising: false, isSidebarHidden: false, canVeil: true,
  showSidebar() {}, showText, report() {}, takeSummaryShown: () => false,
};
const veil = (parts: Partial<NonNullable<MeetingStage['veil']>> = {}) => ({ caption: 'Writing the text', names: [], meetingId: 'new', job: null, ...parts });
const WRITING: Partial<MeetingStage> = { mood: 'write', isSidebarHidden: true, veil: veil() };

/** As much of the page as the words need: where it is, and its lines */
interface Copy { style: Record<string, string>; id?: string; frames?: Keyframe[]; options?: KeyframeAnimationOptions; end?: () => void }
const box = (top: number, height: number, left = 0, width = 1000) => ({ top, height, left, width, bottom: top + height, right: left + width });
let lines: Array<{ id: string; top: number }>;
/** The part of the window beside the sidebar: the page, and the words that sink */
let around: ReturnType<typeof box>;
let copies: Copy[];
const line = ({ id, top }: { id: string; top: number }) => ({
  getBoundingClientRect: () => box(top, 40, 520, 440),
  cloneNode: (): Copy & Record<string, unknown> => {
    const copy: Copy & Record<string, unknown> = {
      id, style: {},
      removeAttribute: (name: string) => { if (name === 'id') delete copy.id; },
      animate: (frames: Keyframe[], options: KeyframeAnimationOptions) => {
        Object.assign(copy, { frames, options });
        return { set onfinish(end: () => void) { copy.end = end; } };
      },
      remove: () => { copies = copies.filter((other) => other !== copy); },
    };
    return copy;
  },
});
const text = { getBoundingClientRect: () => box(90, 610, 500, 500), querySelectorAll: () => lines.map(line) };
const pageNode = { getBoundingClientRect: () => around, querySelector: (selector: string) => (selector === '[data-live-text]' && lines.length > 0 ? text : null) };
const layerNode = { style: {} as Record<string, string>, getBoundingClientRect: () => around, append: (copy: Copy) => { copies.push(copy); }, replaceChildren: () => { copies = []; } };

let stage: MeetingStage;
let queue: InstanceType<typeof SpeakerQueue>;
let isReduced: boolean;
let mounted: number;
let view: ReactTestRenderer | null;
/** What happens to the lines when the page is changed by the stop */
let changeLines: () => void;
function Page() {
  const isVeiled = useMeetingStage().veil !== null;
  useEffect(() => { mounted += 1; }, []);
  useLayoutEffect(() => { if (isVeiled) changeLines(); }, [isVeiled]);
  return <article />;
}
const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
beforeEach(() => {
  [stage, isReduced, mounted, view, lines, copies, tellLevels] = [NOTHING, false, 0, null, [], [], null];
  changeLines = () => {};
  around = box(0, 700);
  layerNode.style = {};
  showText.mockClear();
  queue = new SpeakerQueue({ start: async () => {}, cancel: async () => {}, isBusy: async () => false }, () => {});
  Object.defineProperty(globalThis, 'window', { configurable: true, value: { matchMedia: () => ({ matches: isReduced }) } });
});
afterEach(async () => {
  await act(async () => { view?.unmount(); });
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow); else Reflect.deleteProperty(globalThis, 'window');
});

const become = (next: Partial<MeetingStage>) => act(async () => {
  stage = { ...stage, ...next };
  const element = (
    <SpeakerQueueContext.Provider value={queue}>
      <MeetingStageContext.Provider value={stage}><Stage><Page /></Stage></MeetingStageContext.Provider>
    </SpeakerQueueContext.Provider>
  );
  if (view) view.update(element);
  else view = create(element, { createNodeMock: ({ props }: any) => (props['aria-hidden'] ? layerNode : pageNode) });
});
const classes = (element: ReactTestInstance) => String(element.props.className).split(' ');
/** What is around the page */
const page = () => view!.root.findByType('article').parent!.parent!;
const isHidden = () => [classes(page()).includes('invisible'), page().props.inert];
const button = (name: string) => view!.root.findAll(({ type, children }) => type === 'button' && children.includes(name))[0];
const press = (name: string) => act(async () => { button(name).props.onClick(); });
const said = (element: ReactTestInstance | string): string => (
  typeof element === 'string' ? element : element.props['aria-hidden'] ? '' : element.children.map(said).join('')
);
/** What the veil tells */
const status = () => view!.root.findAll(({ type, props }) => type === 'p' && String(props.className).startsWith('grid '))[0];
/** What only a screen reader gets */
const ready = () => view!.root.findByProps({ role: 'status', className: 'sr-only' });

test('the page below the veil is hidden and cannot be used, but it goes on', async () => {
  await become({});
  expect(isHidden()).toEqual([false, undefined]);
  await become(WRITING);
  expect(isHidden()).toEqual([true, 'true']);
  await become({ mood: 'rise', isRising: true });
  expect(isHidden()).toEqual([true, 'true']);
  await become({ mood: 'fade', isRising: false, veil: null });
  expect(isHidden()).toEqual([false, undefined]);
  expect(mounted).toBe(1);
});

test('the window can be moved below the veil too', async () => {
  await become(WRITING);
  const strip = view!.root.findAll(({ type, props }) => typeof type === 'string' && props['data-tauri-drag-region'] !== undefined);
  expect(strip).toHaveLength(1);
  expect(classes(strip[0])).toContain('h-[50px]');
});

test('the second click of two hits nothing of the veil, which would zoom the window', async () => {
  jest.useFakeTimers();
  try {
    await become(WRITING);
    const isThrough = () => classes(view!.root.findByProps({ 'data-tauri-drag-region': true }).parent!).includes('pointer-events-none');
    expect(isThrough()).toBe(true);
    await act(async () => { jest.advanceTimersByTime(749); });
    expect(isThrough()).toBe(true);
    await act(async () => { jest.advanceTimersByTime(1); });
    expect(isThrough()).toBe(false);
  } finally {
    jest.useRealTimers();
  }
});

test('the page fades out where it was if the sidebar goes with the veil', async () => {
  const margin = () => classes(page()).includes('ml-[200px]');
  await become({});
  await become(WRITING);
  expect(margin()).toBe(true);
  await become({ mood: 'fade', isSidebarHidden: false, veil: null });
  expect(margin()).toBe(false);
  // Most recordings have no sidebar
  await become({ mood: 'voice', isSidebarHidden: true });
  await become(WRITING);
  expect(margin()).toBe(false);
});

test('the light is below the page and the veil above it, and all of it below a dialog', async () => {
  await become(WRITING);
  const main = view!.root.findByType('main');
  // Dialogs are beside it with a z-index of 50, which nothing in here can reach
  expect(classes(main)).toContain('isolate');
  // The page is not covered: the window can be translucent
  expect(classes(main)).not.toContain('overflow-hidden');
  expect(classes(page())).toContain('z-[1]');
  expect(view!.root.findAll(({ type, props }) => type === 'div' && String(props.className).split(' ').includes('z-[2]')).length).toBeGreaterThan(0);
});

test('the light knows what the stage knows', async () => {
  await become({ mood: 'voices', progress: 0.4, flash: 3, veil: veil() });
  expect(light).toMatchObject({ mood: 'voices', progress: 0.4, flash: 3 });
});

test('the light follows the voices during a recording, and begins from silence', async () => {
  await become({});
  expect(tellLevels).toBeNull();
  await become({ mood: 'voice' });
  tellLevels!({ you: 0.7, others: 0 });
  expect(light.levels.current).toEqual({ you: 0.7, others: 0 });
  fallSilent();
  expect(light.levels.current).toEqual({ you: 0, others: 0 });
  tellLevels!({ you: 0.7, others: 0 });
  // The levels end in a pause without a last zero
  await become({ mood: 'off' });
  expect(tellLevels).toBeNull();
  expect(light.levels.current).toEqual({ you: 0, others: 0 });
});

test('the text is offered from the first moment on', async () => {
  await become({ ...WRITING, veil: veil({ meetingId: null }) });
  await press('Show the text');
  expect(showText).toHaveBeenCalledTimes(1);
  await become({ mood: 'strip', isSidebarHidden: false, veil: null });
  expect(isHidden()).toEqual([false, undefined]);
  expect(button('Show the text')).toBeUndefined();
  // It does not come out of anything, it is there
  expect(classes(page())).not.toContain('out-of-light');
});

test('only the newest words are read out, and the ones before go away', async () => {
  await become(WRITING);
  expect(said(status())).toBe('Writing the text');
  const before = status();
  await become({ veil: veil({ caption: 'Telling the voices apart' }) });
  expect(said(status())).toBe('Telling the voices apart');
  expect(status()).toBe(before);
  expect(view!.root.findAllByProps({ className: '[grid-area:1/1] out-of-focus' }).map(({ children }) => children)).toEqual([['Writing the text']]);
  await become({ veil: veil({ caption: 'Writing the summary' }) });
  expect(status().children).toHaveLength(2);
  expect(said(status())).toBe('Writing the summary');
});

test('people have the colors that they have in the meeting', async () => {
  await become({ ...WRITING, veil: veil({ names: [{ key: 'spk_3', name: 'Anna' }, { key: 'spk_0', name: 'Boris' }] }) });
  const people = view!.root.findByType('ul').findAllByType('li');
  expect(people.map(said)).toEqual(['Anna', 'Boris']);
  const dots = people.map((person) => person.findAll(({ type, props }) => type === 'span' && props['aria-hidden'])[0]);
  expect(dots.map(({ props }) => props.style.backgroundColor)).toEqual(['var(--speaker-3)', 'var(--speaker-0)']);
});

test('a screen reader is told once what goes on, and when the meeting is ready', async () => {
  await become({});
  const place = ready();
  expect(said(place)).toBe('');
  await become(WRITING);
  expect(said(place)).toBe('Writing the text');
  expect(view!.root.findAllByProps({ role: 'status' })).toEqual([place]);
  await become({ mood: 'rise', isRising: true });
  expect(said(place)).toBe('Writing the text');
  await become({ mood: 'fade', isRising: false, veil: null });
  expect(said(place)).toBe('The meeting is ready');
  // The same place all the time, or it would not be noticed, and not in the page, which cannot be read out until then
  expect(ready()).toBe(place);
  expect(page().findAllByProps({ role: 'status' })).toEqual([]);
  await become({ mood: 'off' });
  expect(said(place)).toBe('');
  // Whoever has asked for the text has it already
  await become(WRITING);
  await become({ mood: 'strip', veil: null });
  expect(said(place)).toBe('');
});

describe('a company that gets the sound', () => {
  const job: SpeakerJob = { meetingId: 'new', title: 'Weekly', folderPath: '/new', provider: 'tinyasr', model: 'en-ru-uk', language: null };
  const showJob = (its: SpeakerJobStatus) => become({ ...WRITING, veil: veil({ caption: whatHappens(its), job: its }) });

  test('is named, and does not get it if the user refuses. The text can be shown too', async () => {
    queue.add(withCompany(job, 'deepgram/nova-3', 'auto', true));
    await showJob(queue.status('new')!);
    expect(said(status())).toBe('The sound of this meeting will be sent to Deepgram');
    expect(button('Do not send').props.title).toBe('Keep the text of the recording');
    expect(button('Show the text')).toBeDefined();
    await press('Do not send');
    expect(queue.status('new')).toEqual({ running: false, percent: 0 });
    await showJob(queue.status('new')!);
    expect(button('Do not send')).toBeUndefined();
  });

  test('can be stopped when it has got a part of it', async () => {
    const refuse = mock((_meetingId: string) => {});
    queue.refuseCompany = refuse;
    await showJob({ running: true, percent: 40, company: 'Deepgram', isSent: true });
    expect(said(status())).toBe('Deepgram writes the transcript...');
    await press('Cancel');
    expect(refuse.mock.calls).toEqual([['new']]);
  });
});

test('the page comes out of the light from above, and the light goes out over the whole window meanwhile', async () => {
  const place = () => classes(view!.root.findByType('canvas').parent!.parent!);
  await become(WRITING);
  await become({ mood: 'rise', isRising: true });
  // The last words give way
  expect(classes(status().parent!.parent!)).toContain('invisible');
  expect(classes(page())).not.toContain('out-of-light');
  expect(place()).toContain('w-full');
  await become({ mood: 'fade', isRising: false, isSidebarHidden: false, veil: null });
  expect(classes(page())).toContain('out-of-light');
  // The sidebar is there again, and the light does not end at its edge
  expect(place()).toContain('w-screen');
  // But the sidebar can be used
  expect(place()).toContain('pointer-events-none');
  await become({ mood: 'off' });
  expect(classes(page())).not.toContain('out-of-light');
  expect(place()).toContain('w-full');
});

describe('the words of the recording', () => {
  const stop = async () => {
    await become({ mood: 'voice', isSidebarHidden: true });
    await become(WRITING);
  };

  test('sink into the light, the newest first', async () => {
    lines = [{ id: 'segment-a', top: 100 }, { id: 'segment-b', top: 300 }, { id: 'segment-c', top: 600 }];
    await stop();
    expect(copies.map(({ style }) => style.top)).toEqual(['600px', '300px', '100px']);
    expect(copies[0].style).toMatchObject({ position: 'absolute', left: '520px', width: '440px' });
    expect(copies.map(({ options }) => [options!.duration, options!.delay])).toEqual([[950, 0], [950, 75], [950, 150]]);
    // The deeper the light is below them, the longer is the way: 80% of it
    expect(copies.map(({ frames }) => frames!.at(-1))).toEqual([80, 320, 480].map((way) => (
      { transform: `translateY(${way}px) scale(.96,.7)`, filter: 'blur(14px)', opacity: 0 }
    )));
    // Two elements with one ID would not be allowed
    expect(copies.map(({ id }) => id)).toEqual([undefined, undefined, undefined]);
    copies[1].end!();
    expect(copies.map(({ style }) => style.top)).toEqual(['600px', '100px']);
  });

  test('do not sink if nobody sees them, and at most twelve of them do', async () => {
    // 16 can be seen, from 60 to 660. The rest is above and below that
    lines = Array.from({ length: 20 }, (_, index) => ({ id: `segment-${index}`, top: index * 40 - 20 }));
    await stop();
    expect(copies).toHaveLength(12);
    expect(copies[0].style.top).toBe('660px');
    // What has scrolled out of the text above stays cut off
    lines = [{ id: 'segment-a', top: 10 }, { id: 'segment-b', top: 70 }];
    await become({ mood: 'strip', veil: null });
    await stop();
    expect(copies.map(({ style }) => style.top)).toEqual(['70px']);
    expect(layerNode.style.clipPath).toBe('inset(90px 0 0)');
  });

  test('begin where they were seen, and only once', async () => {
    lines = [{ id: 'segment-a', top: 100 }];
    // The page has other things below them as soon as the recording stops
    changeLines = () => { lines = [{ id: 'segment-a', top: 130 }]; };
    await stop();
    expect(lines[0].top).toBe(130);
    expect(copies.map(({ style }) => style.top)).toEqual(['100px']);
    await become({ progress: 0.2, veil: veil() });
    expect(copies).toHaveLength(1);
  });

  test('stay where they are on the screen if the sidebar goes at the stop', async () => {
    lines = [{ id: 'segment-a', top: 100 }];
    around = box(0, 700, 220, 780);
    // It begins further left then, and here also lower
    changeLines = () => { around = box(20, 680); };
    await stop();
    expect(copies[0].style).toMatchObject({ left: '520px', top: '80px', width: '440px' });
    expect(layerNode.style.clipPath).toBe('inset(70px 0 0)');
    // 80% of what is left below them
    expect(copies[0].frames!.at(-1)).toMatchObject({ transform: 'translateY(480px) scale(.96,.7)' });
  });

  test('are gone at once if the text is shown meanwhile', async () => {
    lines = [{ id: 'segment-a', top: 100 }];
    await stop();
    await become({ mood: 'strip', veil: null });
    expect(copies).toEqual([]);
  });

  test('do not move with reduced motion', async () => {
    isReduced = true;
    lines = [{ id: 'segment-a', top: 100 }];
    await stop();
    expect(copies).toEqual([]);
    expect(isHidden()).toEqual([true, 'true']);
  });
});
