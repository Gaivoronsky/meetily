import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { newMode, PENDING, type Dictation } from '../../src/lib/dictation';

const modules = ['@tauri-apps/api/core', '@tauri-apps/api/event', '../../src/contexts/DictationContext', '../../src/components/Dictation/languageModel', '../../src/components/ui/dropdown-menu', '../../src/components/ui/popover', 'sonner'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
const globals = ['window', 'document', 'requestAnimationFrame', 'cancelAnimationFrame', 'ResizeObserver'] as const;
const originalGlobals = globals.map((name) => Object.getOwnPropertyDescriptor(globalThis, name));
const { createObjectURL, revokeObjectURL } = URL;
afterAll(() => {
  modules.forEach((name, index) => mock.module(name, () => originals[index]));
  Object.assign(URL, { createObjectURL, revokeObjectURL });
});

const handlers = new Map<string, (event: { payload: unknown }) => void>();
let stored: Dictation[];
const asked: Array<[string, unknown]> = [];
/** Why a dictation cannot be changed */
let refusal: string | null = null;
mock.module('@tauri-apps/api/core', () => ({
  ...originals[0],
  invoke: async (command: string, args?: unknown) => {
    if (command.endsWith('_speaker') || command.endsWith('_speakers')) {
      asked.push([command, args]);
      if (refusal) throw refusal;
      return talk('Anna');
    }
    if (command === 'get_dictation_peaks') return [0.5, 1];
    if (command === 'get_dictation_audio') return new ArrayBuffer(44);
    if (command === 'list_dictations') return stored;
    if (command === 'get_program_icon') return null;
    throw new Error(command);
  },
}));
mock.module('@tauri-apps/api/event', () => ({
  ...originals[1],
  listen: async (name: string, handler: (event: { payload: unknown }) => void) => {
    handlers.set(name, handler);
    return () => { handlers.delete(name); };
  },
}));
mock.module('../../src/contexts/DictationContext', () => ({
  ...originals[2], useDictation: () => ({ overview: { modes: { active: 'a', modes: [newMode('voice_to_text', 'a')] } } }),
}));
mock.module('../../src/components/Dictation/languageModel', () => ({ ...originals[3], useLanguageModelName: () => (name: string) => name }));
// An open menu needs a browser
const Pass = ({ children }: any) => <>{children}</>;
mock.module('../../src/components/ui/dropdown-menu', () => ({
  ...originals[4], DropdownMenu: Pass, DropdownMenuContent: Pass, DropdownMenuLabel: Pass,
  DropdownMenuTrigger: ({ children, asChild, ...props }: any) => (asChild ? children : <button {...props}>{children}</button>),
  DropdownMenuItem: ({ children, onSelect }: any) => <button role="menuitem" onClick={onSelect}>{children}</button>,
}));
const Popover = ({ children }: { open: boolean; onOpenChange: (open: boolean) => void; children: React.ReactNode }) => <>{children}</>;
mock.module('../../src/components/ui/popover', () => ({ Popover, PopoverTrigger: Pass, PopoverContent: Pass }));
const showError = mock((_text: string, _more?: unknown) => {});
mock.module('sonner', () => ({ ...originals[6], toast: { ...originals[6].toast, error: showError } }));
const { DictationCard } = await import('../../src/components/Dictation/DictationCard');
const { useDictations } = await import('../../src/components/Dictation/useDictations');
const { SpeakerBar } = await import('../../src/components/MeetingDetails/SpeakerBar');

const dictation: Dictation = {
  id: 'one', created_at: '2026-12-29T10:00:00Z', raw_text: 'First. Second. Third.', result: null, error: null, mode_name: 'Voice to text',
  app_id: null, app_name: null, duration_ms: 9000, voice_ms: 100, language_ms: null, words: 3, voice_model: null, language_model: null, prompt: null,
  segments: JSON.stringify([
    { start: 0, end: 2, text: 'First.', speaker: null }, { start: 3, end: 5, text: 'Second.', speaker: null }, { start: 6, end: 9, text: 'Third.', speaker: null },
  ]),
  imported: false,
  app_version: '0.5.0',
  tuned: false,
};

const talk = (name?: string): Dictation => ({
  ...dictation,
  raw_text: `${name ?? 'Speaker 1'}: First.\nSpeaker 2: Second.`,
  segments: JSON.stringify([{ start: 0, end: 2, text: 'First.', speaker: '1', name }, { start: 3, end: 5, text: 'Second.', speaker: '2' }]),
});

/** What the browser would do */
const audio = {
  currentTime: 0, src: '', onloadedmetadata: () => {}, onerror: () => {}, play: async () => { sound().props.onPlay(); }, pause: () => { sound().props.onPause(); },
  removeAttribute: () => {}, load: () => {},
};
/** The metadata of a sound come right after its address and the listeners */
const element = new Proxy(audio, {
  set(target, name, value) {
    if (name === 'onerror') queueMicrotask(() => target.onloadedmetadata());
    return Reflect.set(target, name, value);
  },
});
const rows = [0, 1, 2].map((index) => ({ offsetTop: index * 100, offsetHeight: 100 }));
const list = { scrollTop: 0, clientHeight: 150, children: rows };
let frame: (() => void) | null;
let view: ReactTestRenderer;
const sound = () => view.root.findByType('audio');
const texts = (node: any): string => (typeof node === 'string' ? node : node.children.map(texts).join(''));
const choose = (name: string) => act(async () => { view.root.findAll(({ type, props }) => type === 'button' && props.role === 'menuitem').find((item) => texts(item) === name)!.props.onClick(); });
const button = (title: string) => view.root.findAll((node) => node.type === 'button' && node.props.title === title)[0];
const current = () => view.root.findAll((node) => node.type === 'button' && node.props['aria-current'] === true).map((node) => node.findAllByType('span').at(-1)!.props.children);

beforeEach(() => {
  frame = null;
  handlers.clear();
  Object.assign(list, { scrollTop: 0 });
  const values = { window: globalThis, document: Object.assign(new EventTarget(), { activeElement: {}, body: {} }), requestAnimationFrame: (next: () => void) => { frame = next; return 1; }, cancelAnimationFrame: () => { frame = null; }, ResizeObserver: class { observe() {} disconnect() {} } };
  globals.forEach((name) => Object.defineProperty(globalThis, name, { configurable: true, writable: true, value: values[name] }));
  URL.createObjectURL = () => 'blob:sound';
  URL.revokeObjectURL = () => {};
});
afterEach(async () => {
  await act(async () => { view.unmount(); });
  globals.forEach((name, index) => {
    const original = originalGlobals[index];
    if (original) Object.defineProperty(globalThis, name, original); else delete (globalThis as any)[name];
  });
});

test('the sentence that is playing is marked, and the list follows it', async () => {
  // The same ones at every call, or the menu would look for its place for ever
  const other = Object.assign(new EventTarget(), { focus() {} });
  const createNodeMock = ({ type }: React.ReactElement) => (type === 'ol' ? list : type === 'audio' ? element : other);
  await act(async () => {
    view = create(<DictationCard dictation={dictation} isOpen onToggle={() => {}} onDelete={() => {}} onChanged={() => {}} isSelected={null} onSelect={() => {}} />, { createNodeMock });
  });
  await choose('Segments');
  expect(current()).toEqual([]);
  await act(async () => { view.root.findAll((node) => node.type === 'button' && node.props.title === 'Play from here')[1].props.onClick(); });
  expect(audio.currentTime).toBe(3);
  await act(async () => { frame!(); });
  expect(current()).toEqual(['Second.']);
  expect(list.scrollTop).toBe(50);
  audio.currentTime = 6.2;
  await act(async () => { frame!(); });
  expect(current()).toEqual(['Third.']);
  expect(list.scrollTop).toBe(150);
  // A click on the wave during a pause goes to another sentence
  await act(async () => { audio.pause(); });
  const wave = view.root.findAll((node) => node.type === 'div' && node.props.role === 'slider')[0];
  const at = { button: 0, currentTarget: { getBoundingClientRect: () => ({ left: 0, width: 90 }), setPointerCapture() {} }, clientX: 35 };
  await act(async () => { wave.props.onPointerDown(at); wave.props.onPointerUp(at); });
  expect(audio.currentTime).toBe(3.5);
  expect(current()).toEqual(['Second.']);
  await act(async () => { sound().props.onEnded(); });
  expect(current()).toEqual([]);
});

test('a speaker of a dictation gets a name, and two can be one person', async () => {
  asked.length = 0;
  let shown = talk();
  const other = Object.assign(new EventTarget(), { focus() {} });
  const createNodeMock = ({ type }: React.ReactElement) => (type === 'ol' ? list : type === 'audio' ? element : other);
  const draw = () => <DictationCard dictation={shown} isOpen onToggle={() => {}} onDelete={() => {}} onChanged={(next) => { shown = next; }} isSelected={null} onSelect={() => {}} />;
  await act(async () => { view = create(draw(), { createNodeMock }); });
  expect(view.root.findAllByType(SpeakerBar)).toHaveLength(0);
  await choose('Speakers');
  const names = () => view.root.findAll((node) => node.type === 'button' && node.props.title === 'Play from here').map((row) => row.findAllByType('span')[1].props.children);
  expect(names()).toEqual(['Speaker 1', 'Speaker 2']);
  const bar = () => view.root.findByType(SpeakerBar).props;
  expect(bar().speakers).toEqual([{ key: 'spk_0', name: null, seconds: 2, person_id: null }, { key: 'spk_1', name: null, seconds: 2, person_id: null }]);
  await act(async () => { await bar().onName('spk_0', { kind: 'name', name: 'Anna' }); });
  await act(async () => { view.update(draw()); });
  expect(names()).toEqual(['Anna', 'Speaker 2']);
  await act(async () => { await bar().onName('spk_0', { kind: 'nobody' }); });
  await act(async () => { await bar().onMerge('spk_1', 'spk_0'); });
  expect(asked).toEqual([
    ['rename_dictation_speaker', { id: 'one', speaker: '1', name: 'Anna' }], ['rename_dictation_speaker', { id: 'one', speaker: '1', name: '' }],
    ['merge_dictation_speakers', { id: 'one', from: '2', into: '1' }],
  ]);
  // Its speakers are no people, and Tandem says nothing about their voices
  expect([bar().people, bar().answers, bar().voices]).toEqual([undefined, undefined, undefined]);
  const open = view.root.findAllByType(Popover)[1];
  act(() => { open.props.onOpenChange(true); });
  expect(texts(open)).toBe('Speaker 200:02SaveSame person as:Anna');
  expect(open.findAllByType('input')).toHaveLength(1);
});

test('the window of a speaker keeps what was typed until the dictation has changed', async () => {
  asked.length = 0;
  const other = Object.assign(new EventTarget(), { focus() {} });
  const createNodeMock = ({ type }: React.ReactElement) => (type === 'ol' ? list : type === 'audio' ? element : other);
  await act(async () => { view = create(<DictationCard dictation={talk()} isOpen onToggle={() => {}} onDelete={() => {}} onChanged={() => {}} isSelected={null} onSelect={() => {}} />, { createNodeMock }); });
  await choose('Speakers');
  const first = () => view.root.findAllByType(Popover)[0];
  const save = () => act(async () => { first().findByType('form').props.onSubmit({ preventDefault() {} }); });
  act(() => { first().props.onOpenChange(true); });
  act(() => { first().findByType('input').props.onChange({ target: { value: 'Anna' } }); });
  refusal = 'The speakers of this dictation have changed meanwhile.';
  await save();
  const merge = first().findAllByType('button').find((node) => texts(node) === 'Speaker 2')!;
  await act(async () => { merge.props.onClick(); });
  expect(showError.mock.calls).toEqual([
    ['Could not change the speakers', { description: refusal }], ['Could not change the speakers', { description: refusal }],
  ]);
  expect([first().props.open, first().findByType('input').props.value]).toEqual([true, 'Anna']);
  refusal = null;
  await save();
  expect(first().props.open).toBe(false);
  expect(asked.map(([command]) => command)).toEqual(['rename_dictation_speaker', 'merge_dictation_speakers', 'rename_dictation_speaker']);
});

test('a card that closes keeps its content until it has slid away, but is quiet at once', async () => {
  const moves: string[][] = [];
  let height = 120, isReduced = false;
  const text = { get offsetHeight() { return height; }, animate: ({ height: way }: { height: string[] }) => { moves.push(way); } };
  const other = Object.assign(new EventTarget(), { focus() {} });
  const createNodeMock = ({ type }: React.ReactElement) => (type === 'p' || type === 'span' ? text : type === 'audio' ? element : other);
  const card = (isOpen: boolean) => (
    <DictationCard dictation={dictation} isOpen={isOpen} onToggle={() => {}} onDelete={() => {}} onChanged={() => {}} isSelected={null} onSelect={() => {}} />
  );
  const turn = (isOpen: boolean, next: number) => act(async () => { view.update(card(isOpen)); height = next; });
  const wait = (ms: number) => act(async () => { await new Promise((done) => setTimeout(done, ms)); });
  Object.defineProperty(globalThis, 'matchMedia', { configurable: true, value: () => ({ matches: isReduced }) });

  await act(async () => { view = create(card(true), { createNodeMock }); });
  await act(async () => { button('Play').props.onClick(); });
  expect(button('Pause')).toBeDefined();
  await turn(false, 40);
  expect(button('Play')).toBeDefined();
  // Opened again in time, it goes on with the same content
  await wait(100);
  await turn(true, 120);
  await wait(250);
  expect(view.root.findAllByType('audio')).toHaveLength(1);
  await turn(false, 40);
  await wait(100);
  expect(view.root.findAllByType('audio')).toHaveLength(1);
  await wait(200);
  expect(view.root.findAllByType('audio')).toHaveLength(0);
  expect(moves).toHaveLength(3);
  isReduced = true;
  await turn(true, 120);
  expect(moves).toHaveLength(3);
  Reflect.deleteProperty(globalThis, 'matchMedia');
});

test('a long file tells how far it is', async () => {
  stored = [{ ...dictation, raw_text: '', segments: null, error: PENDING }];
  function History() {
    const { dictations, progress } = useDictations('');
    return dictations?.map((item) => (
      <DictationCard key={item.id} dictation={item} progress={progress[item.id]} isOpen={false} onToggle={() => {}} onDelete={() => {}} onChanged={() => {}} isSelected={null} onSelect={() => {}} />
    ));
  }
  await act(async () => { view = create(<History />); });
  const text = () => view.root.findAllByType('span')[0].props.children;
  expect(text()).toBe('Writing...');
  await act(async () => { handlers.get('dictation-progress')!({ payload: { id: 'one', percent: 45 } }); });
  expect(text()).toBe('Writing... 45%');
  await act(async () => { handlers.get('dictation-progress')!({ payload: { id: 'one', percent: null } }); });
  expect(text()).toBe('Writing...');
});

test('a text from another program has no player', async () => {
  const other = Object.assign(new EventTarget(), { focus() {} });
  const show = (imported: boolean, tuned = false) => act(async () => {
    view = create(<DictationCard dictation={{ ...dictation, segments: null, imported, tuned }} isOpen onToggle={() => {}} onDelete={() => {}} onChanged={() => {}} isSelected={null} onSelect={() => {}} />, { createNodeMock: () => other });
  });
  const again = () => view.root.findAll(({ type, props }) => type === 'button' && /process(ed)? again/i.test(props.title ?? ''))[0].props.disabled;
  const details = async () => {
    await act(async () => { view.root.findAll(({ type, props }) => type === 'button' && props.title === 'Details')[0].props.onClick(); });
    return view.root.findAllByType('dt').map(({ props }) => props.children);
  };
  await show(true);
  expect(view.root.findAllByType('audio')).toHaveLength(0);
  expect(JSON.stringify(view.toJSON())).toContain('There is no sound.');
  expect(again()).toBe(true);
  expect(await details()).toEqual(['Recorded', 'Mode', 'Words']);
  await act(async () => { view.unmount(); });
  await show(false);
  expect(view.root.findAllByType('audio')).toHaveLength(1);
  expect(again()).toBe(false);
  expect(await details()).toContain('Transcription');
  const mode = () => view.root.findAllByType('dd')[1].props.children;
  expect(mode()).toBe('Voice to text');
  await act(async () => { view.unmount(); });
  await show(false, true);
  await details();
  expect(mode()).toBe('Voice to text, tuned for this place');
});

test('an open card has the text, the sound, and then one line with the program, the way of the text and the buttons', async () => {
  const other = Object.assign(new EventTarget(), { focus() {} });
  const written = { ...dictation, result: 'First, second and third.', mode_name: 'Message', app_id: 'com.example.editor', app_name: 'Editor', segments: null };
  const draw = (isOpen: boolean) => (
    <DictationCard dictation={written} isOpen={isOpen} onToggle={() => {}} onDelete={() => {}} onChanged={() => {}} isSelected={null} onSelect={() => {}} />
  );
  await act(async () => { view = create(draw(true), { createNodeMock: ({ type }) => (type === 'audio' ? element : other) }); });
  const places = () => {
    const all = texts(view.root);
    return ['First, second and third.', '00:09', 'Editor', 'ago', 'Message'].map((part) => all.indexOf(part));
  };
  expect(places()).toEqual([...places()].sort((a, b) => a - b));
  expect(places()).not.toContain(-1);
  const titles = () => view.root.findAll(({ type, props }) => type === 'button' && props.title).map(({ props }) => props.title);
  expect(titles()).toEqual(['Close', 'Play', 'Which text is shown', 'Delete', 'Process again', 'Details', 'Copy']);
  // The words as they were spoken, and back
  await choose('As spoken');
  expect(texts(view.root)).toStartWith('First. Second. Third.');
  await choose('Message');
  expect(texts(view.root)).toStartWith('First, second and third.');
  // Closed, only the text can be copied
  await act(async () => { view.update(draw(false)); });
  expect(titles().filter((title) => ['Close', 'Delete', 'Process again', 'Details', 'Copy'].includes(title))).toEqual(['Copy']);
});
