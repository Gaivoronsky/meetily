import React, { useReducer } from 'react';
import { afterAll, afterEach, beforeEach, describe, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import type { Person } from '../../src/lib/people';
import type { MeetingSpeaker } from '../../src/lib/speakers';
import type { KnownVoice, VoiceAnswer } from '../../src/lib/voices';
import type { Transcript, TranscriptSegmentData } from '../../src/types';
import { named, person, textOf, windowIn } from './speaker-window';

const modules = [
  '@tauri-apps/api/core', '@tauri-apps/api/event', 'sonner', '../../src/contexts/ConfigContext', '../../src/contexts/RecordingStateContext',
  // Parts of the page around the speakers, which need more of the app, and the window, which needs a document
  '../../src/components/MeetingDetails/SpeakerOffer', '../../src/components/MeetingDetails/SpeakerProgress', '../../src/components/ui/popover',
];
const originals = await Promise.all(modules.map(async (path) => ({ ...await import(path) })));
const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
afterAll(() => {
  modules.forEach((path, index) => mock.module(path, () => originals[index]));
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow);
  else Reflect.deleteProperty(globalThis, 'window');
});

const NO_SOUND = 'The voice cannot be remembered without a recording.';
const TOO_SHORT = 'The voice cannot be remembered from less than 10 seconds of speech.';
const YES_REMEMBERS = 'Yes also remembers this voice, on this computer. Ask Anna first.';
const OLDEST_GOES = 'The oldest sample goes when you add another.';
const NO_WAY_BACK = 'Both become one speaker, and this cannot be undone.';
const staysInSummary = (name: string): [string, string, unknown] => ['info', `The summary still says ${name}`, expect.objectContaining({ description: 'Write it again to change the name there.' })];
/** `CHANGED_MEANWHILE` as a message */
const CHANGED = ['error', 'This was changed meanwhile', { description: 'Look at the speakers again.' }];
const NEEDS_NAME = 'Give a name and ask the person first. The voice stays on this computer.';
const NEEDS_PERSON = 'A voice needs the name of a person, for example your own.';
const MAKES_ONE = 'is in this meeting already. Both become one speaker, and this cannot be undone.';

/** What Rust has. A test changes it as Rust would do. `speakers` and `answers` can also be promises */
let rust: { speakers: MeetingSpeaker[] | Promise<MeetingSpeaker[]>; people: Person[]; answers: VoiceAnswer[] | Promise<VoiceAnswer[]>; voices: KnownVoice[]; savesSound: boolean };
/** What a command does then. The error is thrown as it is */
let does: Record<string, (args: any) => unknown>;
/** Commands for which a test has said nothing. The page would break on their answer without a word */
const unexpected: string[] = [];
/** Everything that changes something, in its order */
const asked: Array<[string, unknown]> = [];
const invoke = mock(async (command: string, args?: any): Promise<unknown> => {
  // Another list each time, as from Rust
  if (command === 'get_meeting_speakers') return [...await rust.speakers];
  if (command === 'get_people') return rust.people;
  if (command === 'get_voice_answers') return rust.answers;
  if (command === 'get_voices') return rust.voices;
  if (command === 'get_meeting_attendees') return [];
  if (command === 'get_recording_preferences') return { auto_save: rust.savesSound };
  asked.push([command, args]);
  if (!(command in does)) unexpected.push(command);
  return does[command]?.(args);
});
const events = new Map<string, Set<() => void>>();
const emit = (name: string) => act(async () => { events.get(name)?.forEach((listener) => listener()); });
const messages: Array<[string, string, any?]> = [];
const tell = (kind: string) => (text: string, more?: unknown) => { messages.push(more === undefined ? [kind, text] : [kind, text, more]); };
let identifySpeakersAfterRecording: boolean;
const setIdentifySpeakersAfterRecording = mock((_isOn: boolean) => {});
const Popover = ({ children }: { open: boolean; onOpenChange: (open: boolean) => void; children: React.ReactNode }) => children;
const Shown = ({ children }: { children: React.ReactNode }) => children;
const PopoverContent = ({ children }: { className?: string; children: React.ReactNode }) => children;
const fakes: Array<Record<string, unknown>> = [
  { invoke },
  {
    listen: async (name: string, listener: () => void) => {
      events.set(name, (events.get(name) ?? new Set()).add(listener));
      return () => { events.get(name)!.delete(listener); };
    },
  },
  { toast: { success: tell('success'), error: tell('error'), info: tell('info') } },
  { useConfig: () => ({ identifySpeakersAfterRecording, setIdentifySpeakersAfterRecording, companyAfterRecording: null }) },
  { useRecordingState: () => ({ isRecording: false, status: 'idle' }) },
  { SpeakerOffer: () => null }, { SpeakerProgress: () => null }, { Popover, PopoverTrigger: Shown, PopoverContent },
];
modules.forEach((path, index) => mock.module(path, () => ({ ...originals[index], ...fakes[index] })));

const { CHANGED_MEANWHILE, speakersOf, textWithSpeaker, transcriptLine } = await import('../../src/lib/speakers');
const { personMeant, rememberVoice } = await import('../../src/lib/voices');
const { TranscriptPanel } = await import('../../src/components/MeetingDetails/TranscriptPanel');
const { SpeakerAvatars } = await import('../../src/components/SpeakerAvatars');
const { VirtualizedTranscriptView } = await import('../../src/components/VirtualizedTranscriptView');
const { useMeetingSpeakers } = await import('../../src/hooks/useMeetingSpeakers');
const { SpeakerQueueProvider } = await import('../../src/contexts/SpeakerQueueContext');

const about = (state: VoiceAnswer['state'], speaker_key: string, person_id = 'anna', name = 'Anna'): VoiceAnswer => ({ speaker_key, person_id, name, state, is_user: false });
/** Speaker 2, whose window is opened */
const second = named('spk_1', null, null);
const boris = named('spk_0', 'Boris', 'boris');
const people = [person('boris', 'Boris', 2), person('anna', 'Anna', 12), person('hanna', 'Hanna', 1)];

let view: ReactTestRenderer | undefined;
/** Whether the meeting has its recording */
let hasSound: boolean;
let hasSummary: boolean;
/** The text. Another list each time it is read again */
let segments: TranscriptSegmentData[];
const line = (id: string, speaker: string): TranscriptSegmentData => ({ id, text: 'Hello', timestamp: 1, speaker });
let textChanged: () => Promise<void>;
/** The page draws what has changed by itself, as when it reads the text again */
let redraw: () => void;
/** What is about the speakers on the page of a meeting, with the hook that puts it together */
function Meeting() {
  redraw = useReducer((count: number) => count + 1, 0)[1];
  const { speakers, people: known, answers, name, renamePerson, merge, answerVoice, rememberVoice: remember, ...voices } = useMeetingSpeakers('m', segments, textChanged, hasSummary);
  return (
    <>
      <SpeakerAvatars speakers={speakers} />
      <TranscriptPanel
        meetingId="m" title="Weekly" isShort={false} segments={segments} speakers={speakers} people={known} answers={answers}
        voices={{ hasSound, answer: answerVoice, remember, ...voices }}
        onNameSpeaker={name} onRenamePerson={renamePerson} onMergeSpeakers={merge}
        isLoading={false} error={null} onRetry={textChanged} hasMore={false} isLoadingMore={false} loadMoreFailed={false}
        totalCount={segments.length} loadedCount={segments.length} onLoadMore={() => {}} heardId={null} shownId={null}
      />
    </>
  );
}
const page = () => <SpeakerQueueProvider><Meeting /></SpeakerQueueProvider>;
const draw = () => act(async () => { view!.update(page()); });
/** The text is read again */
const readAgain = (next = [...segments]) => { segments = next; return draw(); };
/** By the place of the speaker */
const popover = (index: number) => view!.root.findAllByType(Popover)[index];
const isOpen = (index = 1) => popover(index).props.open;
const turn = (index: number, open: boolean) => act(() => popover(index).props.onOpenChange(open));
/** All labels above the transcript */
const labels = () => view!.root.findAll(({ type, props }) => type === 'button' && /rename or merge$/.test(props.title ?? '')).map(textOf);
const recognized = () => view!.root.findAll(({ type, props }) => typeof type === 'string' && props['aria-label'] === 'Recognized by voice');
/** What a screen reader says after the name of something in the window */
const described = (by: string | undefined) => (by ?? '').split(' ').flatMap((id) => (
  popover(1).findAll(({ type, props }) => typeof type === 'string' && id !== '' && props.id === id).map(textOf)
));
const { field, buttons, box, type, save, press, tick, offered, choose, shown } = windowIn(() => popover(1));
/** Of the window, without the label that opens it */
const names = () => buttons().slice(1).map(textOf);
/** How often the page has put the focus into the field of a window */
let focused: number;
const createNodeMock = ({ type, props }: React.ReactElement<any>) => (type === 'input' && props.role === 'combobox' ? { focus: () => { focused += 1; } } : null);
/** Opens the page and the window of Speaker 2 */
const open = async (speakers: MeetingSpeaker[], answers: typeof rust.answers = []) => {
  Object.assign(rust, { speakers, answers });
  await act(async () => { view = create(page(), { createNodeMock }); });
  turn(1, true);
};
/** Only the names of the commands */
const commands = () => asked.map(([command]) => command);
const remembered = () => asked.filter(([command]) => command === 'remember_voice').map(([, args]) => args);

beforeEach(() => {
  rust = { speakers: [], people, answers: [], voices: [], savesSound: true };
  does = { remember_voice: () => false };
  [hasSound, segments, textChanged, identifySpeakersAfterRecording] = [true, [line('a', 'spk_0'), line('b', 'spk_1')], async () => {}, false];
  [hasSummary, focused] = [false, 0];
  asked.length = messages.length = 0;
  for (const called of [invoke, setIdentifySpeakersAfterRecording]) called.mockClear();
  Object.defineProperty(globalThis, 'window', { configurable: true, value: new EventTarget() });
});
afterEach(async () => {
  await act(async () => view?.unmount());
  view = undefined;
  expect(unexpected.splice(0)).toEqual([]);
});

describe('whom a typed name means', () => {
  /** The same as in the tests of speaker.rs. `other` is Speaker 1 */
  const other = (id: string, name: string) => named('spk_0', name, id);
  const third = (id: string, name: string) => named('spk_2', name, id);
  const own = named('spk_1', 'Anna', 'anna');
  const ONE_NAME = [person('later', 'Anna', 1), person('anna', 'Anna', 1)];
  const byTandem = about('named', 'spk_0');
  const later = (state: VoiceAnswer['state']) => about(state, 'spk_1', 'later');
  const anna = (state: VoiceAnswer['state']) => about(state, 'spk_1');

  type Case = [title: string, others: MeetingSpeaker[], answers: VoiceAnswer[], found: string, warns: boolean, speaker?: MeetingSpeaker];
  const ofOneName: Case[] = [
    ['nothing is said', [], [], 'later', false],
    ['Tandem asks about anna', [], [anna('ask')], 'anna', false],
    ['Tandem asks about later', [], [later('ask')], 'later', false],
    ['anna is refused', [], [anna('refused')], 'later', false],
    ['later is refused', [], [later('refused')], 'anna', false],
    ['both are refused', [], [anna('refused'), later('refused')], 'later', false],
    ['the name is the one from Tandem', [], [anna('named')], 'anna', false, own],
    ['Speaker 1 is anna by Tandem', [other('anna', 'Anna')], [byTandem], 'anna', false],
    ['Speaker 1 is anna by Tandem, refused here', [other('anna', 'Anna')], [byTandem, anna('refused')], 'later', false],
    ['Speaker 1 is later', [other('later', 'Anna')], [], 'later', true],
    ['Speaker 1 is later, and Tandem asks about anna', [other('later', 'Anna')], [anna('ask')], 'anna', false],
    ['Speaker 1 is later, and anna is refused', [other('later', 'Anna')], [anna('refused')], 'later', true],
    ['Speaker 1 is later, refused here', [other('later', 'Anna')], [later('refused')], 'anna', false],
    ['Speaker 1 is anna, refused here', [other('anna', 'Anna')], [anna('refused')], 'later', false],
    ['Speaker 1 is anna, and both are refused', [other('anna', 'Anna')], [anna('refused'), later('refused')], 'anna', true],
    ['the one of the user comes before the one of Tandem', [other('anna', 'Anna'), third('later', 'Anna')], [byTandem], 'later', true],
    ['also anna, and Speaker 1 is anna by the user', [other('anna', 'Anna')], [anna('also')], 'anna', true],
    ['also anna, and Speaker 1 is anna by Tandem', [other('anna', 'Anna')], [byTandem, anna('also')], 'anna', false],
  ];
  const OTHER_CAPITALS = [person('later', 'ANNA', 1), person('anna', 'Anna', 1)];
  const ofOtherCapitals: Array<[...Case, typed: string]> = [
    ['nothing is said', [], [], 'anna', false, second, 'Anna'],
    ['nothing is said', [], [], 'later', false, second, 'ANNA'],
    ['nothing is said', [], [], 'later', false, second, 'anna'],
    ['Tandem asks about anna', [], [anna('ask')], 'anna', false, second, 'ANNA'],
    ['Tandem asks about anna', [], [anna('ask')], 'anna', false, second, 'anna'],
    ['anna is refused', [], [anna('refused')], 'later', false, second, 'Anna'],
    ['Speaker 1 is later', [other('later', 'ANNA')], [], 'anna', false, second, 'Anna'],
    ['Speaker 1 is later', [other('later', 'ANNA')], [], 'later', true, second, 'anna'],
    ['the name is the one from Tandem', [], [anna('named')], 'anna', false, own, 'ANNA'],
  ];

  const check = async (known: Person[], [, others, answers, found, warns, speaker = second]: Case | [...Case, string], typed: string) => {
    const speakers = [others[0] ?? named('spk_0', null, null), speaker, ...others.slice(1)];
    expect(personMeant(typed, speaker, { speakers, people: known, answers })?.id).toBe(found);
    rust.people = known;
    await open(speakers, answers);
    type(typed);
    expect(shown().includes(MAKES_ONE)).toBe(warns);
  };
  for (const row of ofOneName) {
    for (const typed of ['Anna', 'anna ']) test(`two are called Anna, "${typed}": ${row[0]}`, () => check(ONE_NAME, row, typed));
  }
  for (const row of ofOtherCapitals) test(`Anna and ANNA, "${row[6]}": ${row[0]}`, () => check(OTHER_CAPITALS, row, row[6]));

  test('nobody has this name, or the people are not loaded', () => {
    expect(personMeant('Vera', second, { speakers: [boris, second], people })).toBeUndefined();
    // The question has the name itself
    expect(personMeant('anna', second, { speakers: [boris, second], answers: [about('ask', 'spk_1')] })).toEqual({ id: 'anna', name: 'Anna' });
  });
});

describe('the label of a speaker', () => {
  test('has a quiet question, or a sign at a name of Tandem', async () => {
    await open([boris, second], [about('ask', 'spk_1')]);
    expect(labels()).toEqual(['Boris00:30', 'Speaker 2 · Anna?00:30']);
    expect(recognized()).toHaveLength(0);
    rust.answers = [about('also', 'spk_1')];
    await emit('voices-changed');
    expect(labels()[1]).toBe('Speaker 2 · Also Anna?00:30');

    rust.speakers = [boris, named('spk_1', 'Anna', 'anna')];
    rust.answers = [about('named', 'spk_1')];
    await readAgain();
    expect(labels()[1]).toBe('Anna00:30');
    expect(recognized().map(({ props }) => props.title)).toEqual(['Recognized by voice']);
    // The user has confirmed the name
    rust.answers = [];
    await emit('voices-changed');
    expect(labels()[1]).toBe('Anna00:30');
    expect(recognized()).toHaveLength(0);
  });

  test('an answer that does not fit the speaker is not shown', async () => {
    // As for a moment after a change, until the new answers are there
    await open([boris, named('spk_1', 'Vera', 'vera')], [about('ask', 'spk_1'), about('named', 'spk_1'), about('named', 'spk_0')]);
    expect(labels()).toEqual(['Boris00:30', 'Vera00:30']);
    expect(recognized()).toHaveLength(0);
    expect(names()).toEqual(['Another person called Vera', 'Boris']);
  });

  test('whom the user has refused is never seen', async () => {
    await open([boris, second], [about('refused', 'spk_1')]);
    expect(labels()).toEqual(['Boris00:30', 'Speaker 200:30']);
    expect(recognized()).toHaveLength(0);
    expect(names()).toEqual(['Boris']);
    expect(textOf(view!.root)).not.toContain('Anna');
    // Beside a question about somebody else, in both orders
    const both = [about('refused', 'spk_1'), about('ask', 'spk_1', 'hanna', 'Hanna')];
    for (const answers of [both, both.toReversed()]) {
      rust.answers = answers;
      await emit('voices-changed');
      expect(labels()[1]).toBe('Speaker 2 · Hanna?00:30');
      expect(names()).toEqual(['Yes, it is Hanna', 'No', 'Boris']);
      expect(textOf(view!.root).replaceAll('Hanna', '')).not.toMatch(/anna/i);
    }
    // And at a name that Tandem has given
    rust.speakers = [boris, named('spk_1', 'Hanna', 'hanna')];
    rust.answers = [about('refused', 'spk_1'), about('named', 'spk_1', 'hanna', 'Hanna')];
    await readAgain([line('c', 'spk_0'), line('d', 'spk_1')]);
    turn(1, true);
    expect(labels()[1]).toBe('Hanna00:30');
    expect(names()).toEqual(['Yes, it is Hanna', 'Not Hanna', 'Another person called Hanna', 'Boris']);
  });

  test('is the only place with a question', async () => {
    await open([boris, second], [about('ask', 'spk_1')]);
    turn(1, false);
    expect(labels()[1]).toBe('Speaker 2 · Anna?00:30');
    const lines = textOf(view!.root.findByType(VirtualizedTranscriptView));
    expect(lines).toContain('Speaker 2');
    expect(lines).not.toContain('Anna');
    const circles = view!.root.findByType(SpeakerAvatars).findAll(({ type, props }) => type === 'span' && props.role === 'img')[0];
    expect([circles.props.title, textOf(circles)]).toEqual(['Boris, Speaker 2', 'B2']);
    // Copied text and summaries take the speakers from Rust, which has questions elsewhere
    const speakers = await speakersOf('m', segments);
    const said = { ...segments[1], timestamp: '00:01', audio_start_time: 1 } as unknown as Transcript;
    expect([textWithSpeaker(said, speakers), transcriptLine(said, speakers)]).toEqual(['Speaker 2: Hello', '[00:01] Speaker 2: Hello']);
    // Nor has the window of somebody else
    expect(textOf(popover(0))).not.toContain('Anna');
  });
});

describe('what Tandem says in the window of a speaker', () => {
  test('is nothing most of the time: only the checkbox is new', async () => {
    await open([boris, second]);
    expect(names()).toEqual(['Boris']);
    expect(shown()).toBe('Speaker 200:30SaveRemember this voiceGive a name and ask the person first. The voice stays on this computer.Same person as:Boris');
  });

  test('is a question: Yes gives the name and remembers the voice', async () => {
    await open([boris, second], [about('ask', 'spk_1')]);
    // Yes and the checkbox would do the same
    expect(shown()).toBe(`Speaker 2 · Anna?00:30SaveYes, it is AnnaNo${YES_REMEMBERS}Same person as:Boris`);
    expect(box()).toBeUndefined();
    does.answer_voice = () => { rust.answers = []; return [boris, named('spk_1', 'Anna', 'anna')]; };
    await press('Yes, it is Anna');
    expect(asked).toEqual([
      ['answer_voice', { meetingId: 'm', lineId: 'a', speakerKey: 'spk_1', personId: 'anna', answer: 'yes' }], ['remember_voice', { meetingId: 'm', personId: 'anna' }],
    ]);
    expect([isOpen(), labels()[1]]).toEqual([false, 'Anna00:30']);
    expect(messages).toEqual([['success', 'Tandem knows the voice of Anna now']]);
    // It keeps its content while it fades away, and takes nothing more
    expect(shown()).toContain(`Yes, it is AnnaNo${YES_REMEMBERS}`);
    await press('No');
    expect(asked).toHaveLength(2);
    turn(1, true);
    expect(names()).toEqual(['Another person called Anna', 'Boris']);
    expect(box().checked).toBe(false);
  });

  test('No only takes the question away', async () => {
    await open([boris, second], [about('ask', 'spk_1')]);
    does.answer_voice = () => { rust.answers = [about('refused', 'spk_1')]; return [boris, second]; };
    // Also if it was clicked twice
    const no = buttons().find((button) => textOf(button) === 'No')!.props.onClick;
    await act(async () => { no(); no(); });
    expect(asked).toEqual([['answer_voice', { meetingId: 'm', lineId: 'a', speakerKey: 'spk_1', personId: 'anna', answer: 'no' }]]);
    expect([isOpen(), labels()[1], messages]).toEqual([false, 'Speaker 200:30', []]);
  });

  test('can be about somebody who is another speaker already: then both become one', async () => {
    const anna = named('spk_0', 'Anna', 'anna');
    await open([anna, second], [about('also', 'spk_1')]);
    expect(shown()).toContain(`SaveYes, both are AnnaNo${NO_WAY_BACK}${YES_REMEMBERS}Same person as:Anna`);
    expect(box()).toBeUndefined();
    let reloads = 0;
    textChanged = async () => { reloads += 1; };
    await draw();
    does.answer_voice = () => { rust.answers = []; return [{ ...anna, seconds: 60 }]; };
    await press('Yes, both are Anna');
    expect(asked).toEqual([
      ['answer_voice', { meetingId: 'm', lineId: 'a', speakerKey: 'spk_1', personId: 'anna', answer: 'both' }], ['remember_voice', { meetingId: 'm', personId: 'anna' }],
    ]);
    // Their lines belong together now
    expect([labels(), reloads]).toEqual([['Anna01:00'], 1]);
    expect(messages).toEqual([['success', 'Tandem knows the voice of Anna now']]);
  });

  test('is a name that can be taken back or confirmed', async () => {
    const anna = named('spk_1', 'Anna', 'anna');
    await open([boris, anna], [about('named', 'spk_1')]);
    expect(shown()).toBe(`Anna00:30SaveYes, it is AnnaNot Anna${YES_REMEMBERS}Another person called AnnaSame person as:Boris`);
    expect(box()).toBeUndefined();
    does.answer_voice = ({ answer }) => [boris, answer === 'yes' ? anna : second];
    await press('Yes, it is Anna');
    expect(commands()).toEqual(['answer_voice', 'remember_voice']);

    asked.length = 0;
    await readAgain();
    turn(1, true);
    does.answer_voice = () => { rust.answers = [about('refused', 'spk_1')]; return [boris, second]; };
    await press('Not Anna');
    expect(asked).toEqual([['answer_voice', { meetingId: 'm', lineId: 'a', speakerKey: 'spk_1', personId: 'anna', answer: 'no' }]]);
    expect(labels()[1]).toBe('Speaker 200:30');
  });

  test('the buttons are read with what they do', async () => {
    const anna = named('spk_1', 'Anna', 'anna');
    const read = (label: string) => described(buttons().find((button) => textOf(button) === label)!.props['aria-describedby']);
    await open([boris, second], [about('ask', 'spk_1')]);
    expect([read('Yes, it is Anna'), read('No')]).toEqual([[YES_REMEMBERS], []]);
    await act(async () => view!.unmount());
    await open([named('spk_0', 'Anna', 'anna'), second], [about('also', 'spk_1')]);
    expect([read('Yes, both are Anna'), read('No')]).toEqual([[NO_WAY_BACK, YES_REMEMBERS], []]);
    await act(async () => view!.unmount());
    hasSound = false;
    await open([boris, anna], [about('named', 'spk_1')]);
    expect([read('Yes, it is Anna'), read('Not Anna')]).toEqual([[NO_SOUND], []]);
  });

  test('all of it can be reached, however low the window of the app is', async () => {
    await open([boris, second], [about('ask', 'spk_1')]);
    const { className } = popover(1).findByType(PopoverContent).props;
    expect(className!.split(' ')).toEqual(expect.arrayContaining(['max-h-[var(--radix-popover-content-available-height)]', 'overflow-y-auto']));
  });

  test('gives way to the checkbox as soon as another name is typed', async () => {
    await open([boris, second], [about('ask', 'spk_1')]);
    type('B');
    expect(names()).toEqual(['Boris']);
    expect(shown()).not.toContain(YES_REMEMBERS);
    expect(box().checked).toBe(false);
    type(' ');
    expect(names()).toEqual(['Yes, it is Anna', 'No', 'Boris']);
    expect(box()).toBeUndefined();
  });

  test('a checkbox that is not there any more counts for nothing', async () => {
    rust.people = [...people, person('other', 'Anna', 1)];
    const anna = named('spk_1', 'Anna', 'anna');
    does.name_meeting_speaker = () => [boris, anna];
    for (const give of [() => press('Another person called Anna'), () => choose(0)]) {
      await open([boris, anna], [about('named', 'spk_1')]);
      type('Ann');
      tick();
      type('Anna');
      expect(box()).toBeUndefined();
      await give();
      expect(asked.splice(0).map(([command]) => command)).toEqual(['name_meeting_speaker']);
      await act(async () => view!.unmount());
    }
  });

  test('a written summary keeps a name that is taken back, and the user is told', async () => {
    const anna = named('spk_1', 'Anna', 'anna');
    const olga = named('spk_1', 'Olga', 'olga');
    const typed = (name: string) => async () => { type(name); await save(); };
    /** What is told if a speaker who is Anna is `after` it */
    const told = async (after: MeetingSpeaker[], give: () => Promise<unknown>, isGuess = true) => {
      does.answer_voice = does.name_meeting_speaker = () => { rust.answers = []; return after; };
      await open([boris, anna], isGuess ? [about('named', 'spk_1')] : []);
      await give();
      expect(isOpen(0)).toBe(false);
      await act(async () => view!.unmount());
      return messages.splice(0).filter(([, text]) => !text.startsWith('Tandem knows'));
    };
    // There is none
    expect(await told([boris, second], () => press('Not Anna'))).toEqual([]);
    hasSummary = true;
    expect(await told([boris, second], () => press('Not Anna'))).toEqual([staysInSummary('Anna')]);
    expect(await told([boris, olga], typed('Olga'))).toEqual([staysInSummary('Anna')]);
    expect(await told([boris, second], typed(''))).toEqual([staysInSummary('Anna')]);
    // Both are one speaker now
    expect(await told([boris], typed('Boris'))).toEqual([staysInSummary('Anna')]);
    // The name is still right
    expect(await told([boris, anna], () => press('Yes, it is Anna'))).toEqual([]);
    expect(await told([boris, { ...anna, person_id: 'other' }], () => press('Another person called Anna'))).toEqual([]);
    // It was the name of the user, who knows it. The window says it where a name is changed everywhere
    expect(await told([boris, olga], async () => { await typed('Olga')(); await press('Somebody else'); }, false)).toEqual([]);
    // Nothing has changed
    does.answer_voice = () => { throw 'The answer could not be saved.'; };
    await open([boris, anna], [about('named', 'spk_1')]);
    await press('Not Anna');
    expect(messages).toEqual([['error', 'The answer could not be saved', {}]]);
  });

  test('an answer that does not fit any more is told, and the page looks again', async () => {
    await open([boris, second], [about('ask', 'spk_1')]);
    does.answer_voice = () => { rust.answers = []; throw 'This was changed meanwhile. Look at the speakers again.'; };
    await press('Yes, it is Anna');
    expect(messages).toEqual([['error', 'This was changed meanwhile', { description: 'Look at the speakers again.' }]]);
    expect([isOpen(), labels()[1], names(), remembered()]).toEqual([true, 'Speaker 200:30', ['Boris'], []]);
  });

  test('the focus goes into the field after an answer that has not worked: its button can be gone', async () => {
    await open([boris, second], [about('ask', 'spk_1')]);
    let fail!: () => void;
    does.answer_voice = () => { rust.answers = []; return new Promise((_, refuse) => { fail = () => refuse('The answer could not be saved.'); }); };
    await press('Yes, it is Anna');
    expect(focused).toBe(0);
    await act(async () => fail());
    expect([names(), focused]).toEqual([['Boris'], 1]);
    // Not if the user has closed the window: they are somewhere else then
    does.merge_meeting_speakers = () => new Promise((_, refuse) => { fail = () => refuse('Database is locked'); });
    await press('Boris');
    turn(1, false);
    await act(async () => fail());
    expect(focused).toBe(1);
    // Nor after one that has worked
    turn(1, true);
    does.name_meeting_speaker = () => [boris, named('spk_1', 'Olga', 'olga')];
    type('Olga');
    await save();
    expect([isOpen(), focused]).toEqual([false, 1]);
  });

  test('a voice that cannot be remembered keeps the name, and the user reads why', async () => {
    await open([boris, second], [about('ask', 'spk_1')]);
    does.answer_voice = () => { rust.answers = []; return [boris, named('spk_1', 'Anna', 'anna')]; };
    does.remember_voice = () => { throw 'There seems to be more than one voice here, so Tandem has not remembered it.'; };
    await press('Yes, it is Anna');
    expect([isOpen(), labels()[1]]).toEqual([false, 'Anna00:30']);
    expect(messages).toEqual([['error', 'Could not remember the voice of Anna', expect.objectContaining({ description: 'There seems to be more than one voice here, so Tandem has not remembered it.' })]] as any);
  });

  test('a new name for a name of Tandem corrects no person', async () => {
    await open([boris, named('spk_1', 'Anna', 'anna')], [about('named', 'spk_1')]);
    does.name_meeting_speaker = () => [boris, named('spk_1', 'Olga', 'olga')];
    type('Olga');
    await save();
    // Not a word about "Rename everywhere"
    expect(asked).toEqual([['name_meeting_speaker', { meetingId: 'm', lineId: 'a', speakerKey: 'spk_1', who: { kind: 'name', name: 'Olga' } }]]);
    expect(isOpen()).toBe(false);
  });

  test('only other capitals of it do, and then the name is confirmed first', async () => {
    const before = named('spk_1', 'anna', 'anna');
    rust.people = [person('boris', 'Boris', 2), person('anna', 'anna', 12)];
    await open([boris, before], [about('named', 'spk_1', 'anna', 'anna')]);
    type('Anna');
    await save();
    expect(shown()).toContain('anna is in 12 meetings. Is Anna the right name, or somebody else?');
    expect(names()).toEqual(['Rename everywhere', 'Somebody else']);
    // It has not worked: the name is not changed anywhere
    does.answer_voice = () => { throw 'The answer could not be saved.'; };
    await press('Rename everywhere');
    expect([commands(), isOpen()]).toEqual([['answer_voice'], true]);

    asked.length = 0;
    does.answer_voice = () => { rust.answers = []; return [boris, before]; };
    does.rename_person = ({ name }) => { rust.speakers = [boris, { ...before, name }]; return [person('anna', name, 12)]; };
    await press('Rename everywhere');
    expect(asked).toEqual([
      ['answer_voice', { meetingId: 'm', lineId: 'a', speakerKey: 'spk_1', personId: 'anna', answer: 'yes' }], ['rename_person', { id: 'anna', name: 'Anna' }],
    ]);
    expect([isOpen(), labels()[1]]).toEqual([false, 'Anna00:30']);
  });

  test('whoever is here only by Tandem does not count as somebody of this meeting', async () => {
    const byTandem = named('spk_0', 'Anna', 'anna');
    await open([byTandem, second], [about('named', 'spk_0')]);
    type('Ann');
    expect(offered()).toEqual([['Anna', '12 meetings'], ['Hanna', '1 meeting']]);
    type('Anna');
    expect(shown()).not.toContain(MAKES_ONE);
    // The same with the name of the user
    rust.answers = [];
    await emit('voices-changed');
    expect(offered()).toEqual([['Hanna', '1 meeting']]);
    expect(shown()).toContain(`Anna ${MAKES_ONE}`);
  });

  test('two speakers are offered as one only if both names are of the user', async () => {
    const twins = [named('spk_0', 'Anna', 'anna'), named('spk_1', 'Anna', 'anna')];
    const offer = 'Another speaker is Anna too. Putting both together cannot be undone.';
    for (const [answers, isOffered] of [[[], true], [[about('named', 'spk_0')], false], [[about('named', 'spk_1')], false]] as const) {
      await open(twins, [...answers]);
      expect(shown().includes(offer)).toBe(isOffered);
      // Both can still be put together
      expect(names()).toContain(isOffered ? 'Put both together' : 'Anna');
      await act(async () => view!.unmount());
    }
  });
});

describe('Remember this voice', () => {
  test('is off each time the window opens, and says what it means', async () => {
    await open([boris, second]);
    expect([box().checked, box().disabled]).toEqual([false, false]);
    tick();
    expect(box().checked).toBe(true);
    turn(1, false);
    turn(1, true);
    expect(box().checked).toBe(false);
    type('Anna');
    expect(shown()).toContain('The voice stays on this computer. Ask Anna first.');
  });

  test('says what is missing as long as nobody is named: otherwise it would do nothing without a word', async () => {
    await open([boris, second]);
    for (const [typed, text] of [['', NEEDS_NAME], ['You', NEEDS_PERSON], [' speaker 7 ', NEEDS_PERSON], ['Olga', 'The voice stays on this computer. Ask Olga first.'], ['  ', NEEDS_NAME]]) {
      type(typed);
      expect(described(box()['aria-describedby'])).toEqual([text]);
      // It can be chosen before the name is typed
      expect(box().disabled).toBe(false);
    }
  });

  const olga = named('spk_1', 'Olga', 'olga');
  const ways: Array<[string, typed: string, give: () => Promise<unknown>, who: unknown]> = [
    ['Save', 'Olga', () => save(), { kind: 'name', name: 'Olga' }],
    ['a suggestion', 'Hanna', () => choose(0), { kind: 'person', id: 'hanna' }],
    ['Another person', 'Hanna', () => press('Another person called Hanna'), { kind: 'new', name: 'Hanna' }],
  ];
  for (const [way, typed, give, who] of ways) {
    test(`counts for ${way}: the person whom Rust gives is meant`, async () => {
      await open([boris, second]);
      does.name_meeting_speaker = () => [boris, olga];
      tick();
      type(typed);
      await give();
      expect(asked).toEqual([['name_meeting_speaker', { meetingId: 'm', lineId: 'a', speakerKey: 'spk_1', who }], ['remember_voice', { meetingId: 'm', personId: 'olga' }]]);
      expect(messages).toEqual([['success', 'Tandem knows the voice of Olga now']]);
    });

    test(`${way} without it remembers nothing`, async () => {
      await open([boris, second]);
      does.name_meeting_speaker = () => [boris, olga];
      type(typed);
      await give();
      expect([commands(), messages]).toEqual([['name_meeting_speaker'], []]);
    });
  }

  test('counts for Rename everywhere and Somebody else', async () => {
    const start = async (press_: string) => {
      await open([boris, named('spk_1', 'Hana', 'hanna')]);
      type('Hanka');
      tick();
      await save();
      expect(commands()).toEqual([]);
      expect(box().checked).toBe(true);
      await press(press_);
      expect(isOpen()).toBe(false);
      await act(async () => view!.unmount());
      return [asked.splice(0), messages.splice(0)];
    };
    // The speakers with the new name come only later
    does.rename_person = () => people;
    expect(await start('Rename everywhere')).toEqual([
      [['rename_person', { id: 'hanna', name: 'Hanka' }], ['remember_voice', { meetingId: 'm', personId: 'hanna' }]],
      [['success', 'Tandem knows the voice of Hanka now']],
    ]);
    does.name_meeting_speaker = () => [boris, named('spk_1', 'Hanka', 'new')];
    expect(await start('Somebody else')).toEqual([
      [['name_meeting_speaker', { meetingId: 'm', lineId: 'a', speakerKey: 'spk_1', who: { kind: 'new', name: 'Hanka' } }], ['remember_voice', { meetingId: 'm', personId: 'new' }]],
      [['success', 'Tandem knows the voice of Hanka now']],
    ]);
  });

  test('with an unchanged name of the user Save only remembers', async () => {
    await open([boris, named('spk_1', 'Anna', 'anna')]);
    tick();
    await save();
    expect(asked).toEqual([['remember_voice', { meetingId: 'm', personId: 'anna' }]]);
    expect([isOpen(), messages]).toEqual([false, [['success', 'Tandem knows the voice of Anna now']]]);
    // Once for each opening
    await save();
    expect(remembered()).toHaveLength(1);
  });

  test('with an unchanged name of Tandem Save confirms the name, but not the voice: only Yes says that', async () => {
    const anna = named('spk_1', 'Anna', 'anna');
    await open([boris, anna], [about('named', 'spk_1')]);
    does.answer_voice = () => { rust.answers = []; return [boris, anna]; };
    await save();
    expect(asked).toEqual([['answer_voice', { meetingId: 'm', lineId: 'a', speakerKey: 'spk_1', personId: 'anna', answer: 'yes' }]]);
    expect([isOpen(), messages]).toEqual([false, []]);
    expect(recognized().filter(({ type }) => type === 'span')).toHaveLength(0);
    // An empty field is no answer to a question
    await act(async () => view!.unmount());
    await open([boris, second], [about('ask', 'spk_1')]);
    await save();
    expect([asked.length, isOpen(), labels()[1]]).toEqual([1, false, 'Speaker 2 · Anna?00:30']);
  });

  test('a name of nobody is saved, and nothing is remembered', async () => {
    for (const [typed, who] of [['You', { kind: 'name', name: 'You' }], ['Speaker 7', { kind: 'name', name: 'Speaker 7' }], ['', { kind: 'nobody' }]] as const) {
      await open([boris, named('spk_1', 'Anna', 'anna')]);
      does.name_meeting_speaker = () => [boris, named('spk_1', typed || null, null)];
      type(typed);
      tick();
      await save();
      expect(asked.splice(0)).toEqual([['name_meeting_speaker', { meetingId: 'm', lineId: 'a', speakerKey: 'spk_1', who }]]);
      await act(async () => view!.unmount());
      // The name was not changed
      await open([boris, named('spk_1', typed || null, null)]);
      tick();
      await save();
      expect([asked, isOpen(), messages]).toEqual([[], false, []]);
      await act(async () => view!.unmount());
    }
  });

  test('if two speakers become one, the person whom the user has meant is remembered', async () => {
    // Two are called Anna, and both speak here
    rust.people = [person('later', 'Anna', 3), ...people];
    const speakers = [named('spk_0', 'Anna', 'later'), second, named('spk_2', 'Anna', 'anna')];
    await open(speakers, [about('ask', 'spk_1')]);
    does.name_meeting_speaker = () => [speakers[0], speakers[2]];
    type('anna');
    tick();
    await save();
    expect(remembered()).toEqual([{ meetingId: 'm', personId: 'anna' }]);
    expect(messages).toEqual([['success', 'Tandem knows the voice of Anna now']]);
  });

  test('cannot be chosen without a recording, or after too few words, and says why', async () => {
    const short = { ...second, seconds: 9.9 };
    for (const [speaker, sound, reason] of [[second, false, NO_SOUND], [short, true, TOO_SHORT], [short, false, NO_SOUND]] as const) {
      hasSound = sound;
      await open([boris, speaker]);
      expect([box().disabled, box().checked]).toEqual([true, false]);
      expect(shown()).toContain(reason);
      expect(shown()).not.toContain('stays on this computer');
      await act(async () => view!.unmount());
    }
    [hasSound] = [true];
    await open([boris, { ...second, seconds: 10 }]);
    expect(box().disabled).toBe(false);
  });

  test('the recording turns out to be gone while it is chosen', async () => {
    await open([boris, second]);
    tick();
    type('Olga');
    hasSound = false;
    await draw();
    expect([box().checked, box().disabled]).toEqual([false, true]);
    does.name_meeting_speaker = () => [boris, olga];
    await save();
    expect([commands(), messages]).toEqual([['name_meeting_speaker'], []]);
  });

  test('Yes says why too, and confirms the name all the same', async () => {
    hasSound = false;
    await open([boris, second], [about('ask', 'spk_1')]);
    expect(shown().split(NO_SOUND)).toHaveLength(2);
    expect(shown()).not.toContain(YES_REMEMBERS);
    type('Olga');
    expect(described(box()['aria-describedby'])).toEqual([NO_SOUND]);
    type('');
    does.answer_voice = () => [boris, named('spk_1', 'Anna', 'anna')];
    await press('Yes, it is Anna');
    expect([commands(), messages]).toEqual([['answer_voice'], []]);
  });

  test('says what goes if the person has ten samples already', async () => {
    const samples = (person_id: string, count: number, meeting_id: string | null = null): KnownVoice[] => (
      Array.from({ length: count }, (_, index) => ({ id: `${person_id}-${meeting_id}-${index}`, person_id, meeting_id, seconds: 20 }))
    );
    rust.voices = [...samples('anna', 10, 'n'), ...samples('boris', 9), ...samples('hanna', 9), ...samples('hanna', 1, 'm')];
    await open([boris, second], [about('ask', 'spk_1')]);
    expect(shown()).toContain(`${YES_REMEMBERS} ${OLDEST_GOES}`);
    // The new sample of Hanna takes the place of the one from this meeting
    for (const [typed, isFull] of [['Anna', true], ['Boris', false], ['Hanna', false], ['Olga', false], ['anna', true]] as const) {
      type(typed);
      expect(described(box()['aria-describedby'])).toEqual([`The voice stays on this computer. Ask ${typed} first.${isFull ? ` ${OLDEST_GOES}` : ''}`]);
    }
    await act(async () => view!.unmount());

    // Another name can be one for the same person
    await open([boris, named('spk_1', 'Anna', 'anna')]);
    expect(shown()).toContain(OLDEST_GOES);
    type('Anne');
    expect(shown()).not.toContain(OLDEST_GOES);
    await save();
    expect(names()).toContain('Rename everywhere');
    expect(shown()).toContain(OLDEST_GOES);
    await act(async () => view!.unmount());

    // Nothing is remembered, so nothing goes
    hasSound = false;
    await open([boris, second], [about('ask', 'spk_1')]);
    expect(shown()).not.toContain(OLDEST_GOES);
    type('Anna');
    expect(shown()).not.toContain(OLDEST_GOES);
  });

  test('both speakers count if they become one', async () => {
    const anna = named('spk_0', 'Anna', 'anna');
    await open([anna, { ...second, seconds: 4 }], [about('also', 'spk_1')]);
    expect(shown()).toContain(YES_REMEMBERS);
    // By itself this one has too little
    type('Olga');
    expect([box().disabled, shown().includes(TOO_SHORT)]).toEqual([true, true]);
  });
});

describe('a voice that is remembered', () => {
  test('is told at the end, and nothing waits for it, not even the page', async () => {
    await open([boris, second]);
    let finish!: (isFirst: boolean) => void;
    does.name_meeting_speaker = () => [boris, named('spk_1', 'Olga', 'olga')];
    does.remember_voice = () => new Promise((done) => { finish = done; });
    tick();
    type('Olga');
    await save();
    expect([isOpen(), labels()[1], messages]).toEqual([false, 'Olga00:30', []]);
    // Another speaker can be named meanwhile
    turn(0, true);
    expect(isOpen(0)).toBe(true);
    await act(async () => view!.unmount());
    view = undefined;
    await act(async () => finish(false));
    expect(messages).toEqual([['success', 'Tandem knows the voice of Olga now']]);
  });

  test('or the reason is told', async () => {
    does.remember_voice = () => { throw 'Not while something is recorded.'; };
    expect(await rememberVoice('m', { id: 'anna', name: 'Anna' })).toBe(false);
    expect(messages).toEqual([['error', 'Could not remember the voice of Anna', expect.objectContaining({ description: 'Not while something is recorded.' })]] as any);
    does.remember_voice = () => false;
    expect(await rememberVoice('m', { id: 'anna', name: 'Anna' })).toBe(true);
  });

  const NEEDS_SPEAKERS = 'To recognize people in new meetings, Tandem has to identify the speakers after every recording.';
  const first = async () => {
    does.remember_voice = () => true;
    // The page of a person does the same
    await act(async () => { view = create(<SpeakerQueueProvider>{null}</SpeakerQueueProvider>); });
    await act(async () => { await rememberVoice('m', { id: 'anna', name: 'Anna' }); });
    return messages;
  };

  test('the first one of all offers to identify the speakers after every recording, and waits', async () => {
    const [[kind, text, more]] = await first();
    expect(messages).toHaveLength(1);
    expect([kind, text]).toEqual(['success', 'Tandem knows the voice of Anna now']);
    expect(more).toMatchObject({ description: NEEDS_SPEAKERS, duration: Infinity, action: { label: 'Turn on' } });
    expect(setIdentifySpeakersAfterRecording).not.toHaveBeenCalled();
    more.action.onClick();
    expect(setIdentifySpeakersAfterRecording.mock.calls).toEqual([[true]]);
  });

  test('it has no button without the recordings, because the setting needs them', async () => {
    rust.savesSound = false;
    const [[, , more]] = await first();
    expect(more).toMatchObject({ description: NEEDS_SPEAKERS, duration: Infinity });
    expect(more.action).toBeUndefined();
  });

  test('it is like the others if the speakers are identified already', async () => {
    identifySpeakersAfterRecording = true;
    expect(await first()).toEqual([['success', 'Tandem knows the voice of Anna now']]);
    // The settings show it as off then
    messages.length = 0;
    rust.savesSound = false;
    expect((await first())[0][2]?.description).toBe(NEEDS_SPEAKERS);
  });
});

describe('the page of a meeting', () => {
  const loads = () => invoke.mock.calls.filter(([command]) => command === 'get_voice_answers').length;

  test('loads the answers with the speakers, after every change, and when voices have changed', async () => {
    await open([boris, second]);
    expect(invoke).toHaveBeenCalledWith('get_voice_answers', { meetingId: 'm' });
    const isLoadedBy = async (what: () => Promise<unknown>) => {
      const before = loads();
      await what();
      return loads() > before;
    };
    const anna = named('spk_1', 'Anna', 'anna');
    does.name_meeting_speaker = () => [boris, anna];
    expect(await isLoadedBy(async () => { type('Anna'); await save(); })).toBe(true);
    does.rename_person = () => people;
    turn(1, true);
    type('Anne');
    await save();
    expect(await isLoadedBy(() => press('Rename everywhere'))).toBe(true);
    expect(await isLoadedBy(() => emit('voices-changed'))).toBe(true);
    // For example after a new search
    expect(await isLoadedBy(() => readAgain())).toBe(true);
    rust.answers = [about('ask', 'spk_1')];
    rust.speakers = [boris, second];
    await readAgain();
    does.answer_voice = () => [boris, second];
    turn(1, true);
    expect(await isLoadedBy(() => press('No'))).toBe(true);
    does.merge_meeting_speakers = () => [boris];
    turn(1, true);
    expect(await isLoadedBy(() => press('Boris'))).toBe(true);
    // The answers, and how many samples somebody has
    expect(events.get('voices-changed')!.size).toBe(2);
  });

  const anna = named('spk_1', 'Anna', 'anna');
  const olga = named('spk_1', 'Olga', 'olga');
  /** Whether the user is asked if a new name is right in all meetings */
  const isAsked = () => names().includes('Rename everywhere');
  const saveButton = () => popover(1).findAllByType('button').find((button) => textOf(button) === 'Save')!.props;
  /** The answers come when the test wants it */
  const later = () => {
    let come!: (answers: VoiceAnswer[]) => void;
    let fail!: (reason: string) => void;
    const answers = new Promise<VoiceAnswer[]>((done, refuse) => { [come, fail] = [done, refuse]; });
    return { answers, come: (all: VoiceAnswer[]) => act(async () => come(all)), fail: () => act(async () => fail('no')) };
  };
  const quietly = async (work: () => Promise<void>) => {
    const complain = console.error;
    console.error = () => {};
    try { await work(); } finally { console.error = complain; }
  };

  test('waits with Save until it knows whether the name is from Tandem', async () => {
    does.name_meeting_speaker = () => [boris, olga];
    does.answer_voice = () => [boris, anna];
    // It is from Tandem, so somebody else speaks here. Or it is one of the user, who can have made a mistake in it
    for (const [answers, isQuestion] of [[[about('named', 'spk_1')], false], [[], true]] as const) {
      const waiting = later();
      await open([boris, anna], waiting.answers);
      type('Olga');
      tick();
      await save();
      expect([commands(), isAsked(), saveButton().disabled]).toEqual([[], false, true]);
      rust.answers = [...answers];
      await waiting.come([...answers]);
      expect([isAsked(), commands(), isOpen()]).toEqual(isQuestion ? [true, [], true] : [false, ['name_meeting_speaker', 'remember_voice'], false]);
      asked.length = 0;
      await act(async () => view!.unmount());
    }
    // An unchanged name is confirmed
    const waiting = later();
    await open([boris, anna], waiting.answers);
    await save();
    await waiting.come([about('named', 'spk_1')]);
    expect(commands()).toEqual(['answer_voice']);
  });

  test('forgets the Save that waits when something else is typed, or when the window is closed', async () => {
    for (const change of [() => type('Olg'), () => turn(1, false)]) {
      const waiting = later();
      await open([boris, anna], waiting.answers);
      type('Olga');
      await save();
      change();
      await waiting.come([about('named', 'spk_1')]);
      expect([commands(), saveButton().disabled]).toEqual([[], false]);
      await act(async () => view!.unmount());
    }
  });

  test('asks if nobody can say whether the name is from Tandem', () => quietly(async () => {
    const waiting = later();
    await open([boris, anna], waiting.answers);
    type('Olga');
    await save();
    await waiting.fail();
    expect([isAsked(), commands(), saveButton().disabled]).toEqual([true, [], false]);
    // They were known, but nobody knows whether they still are right
    rust.answers = [about('named', 'spk_1')];
    await emit('voices-changed');
    expect(isAsked()).toBe(false);
    rust.answers = Promise.reject('no');
    await emit('voices-changed');
    expect(isAsked()).toBe(true);
    does.name_meeting_speaker = () => [boris, olga];
    await press('Somebody else');
    expect([commands(), isOpen()]).toEqual([['name_meeting_speaker'], false]);
  }));

  test('the question about a new name goes if it turns out that the name is from Tandem', async () => {
    await open([boris, anna]);
    type('Olga');
    await save();
    expect(isAsked()).toBe(true);
    rust.answers = [about('named', 'spk_1')];
    await emit('voices-changed');
    expect([isAsked(), field().value]).toEqual([false, 'Olga']);
    // Other capitals are still a correction
    type('ANNA');
    await save();
    expect(isAsked()).toBe(true);
  });

  describe('whose text was written anew by a search for speakers', () => {
    /** Until the text is read again */
    let reading: Promise<void>;
    const settled = (also = () => {}) => act(async () => { also(); await reading; });
    /** The first line in the database */
    let first: string;
    let isRead: number;
    beforeEach(() => {
      [first, isRead] = ['a', 0];
      const read = async () => {
        isRead += 1;
        for (const next of [[], [line(first, 'spk_0'), line(`${first} 2`, 'spk_1')]]) {
          segments = next;
          redraw();
          await new Promise((done) => { setTimeout(done); });
        }
      };
      reading = Promise.resolve();
      textChanged = () => (reading = read());
      const check = (result: MeetingSpeaker[]) => ({ lineId }: { lineId: string }) => {
        if (lineId !== first) throw CHANGED_MEANWHILE;
        return result;
      };
      const olga = named('spk_1', 'Olga', 'olga');
      Object.assign(does, { name_meeting_speaker: check([boris, olga]), answer_voice: check([boris, olga]), merge_meeting_speakers: check([boris]) });
    });
    /** The keys are other people now. The page does not know it yet */
    const search = (answers: VoiceAnswer[] = []) => { first = 'new'; Object.assign(rust, { speakers: [named('spk_0', 'Hanna', 'hanna'), second], answers }); };

    const says: Array<[string, () => Promise<unknown>, VoiceAnswer[], unknown[]]> = [
      ['a name', async () => { type('Olga'); await save(); }, [], CHANGED],
      ['Yes', () => press('Yes, it is Anna'), [about('ask', 'spk_1')], CHANGED],
      ['Same person as', () => press('Boris'), [], ['error', 'Could not put the speakers together', { description: CHANGED_MEANWHILE }]],
    ];
    for (const [what, say, answers, message] of says) {
      test(`${what} does not go to whoever has the key now, and everything is read again`, async () => {
        await open([boris, second], answers);
        // Tandem can ask the same about the other voice
        search(answers);
        if (answers.length === 0) tick();
        await say();
        await settled();
        expect([messages, remembered(), isRead]).toEqual([[message], [], 1] as any);
        expect([isOpen(), labels()[0], asked.length]).toEqual([false, 'Hanna00:30', 1]);
        // The user sees now who that is
        turn(1, true);
        type('Olga');
        await save();
        expect(asked.at(-1)).toEqual(['name_meeting_speaker', { meetingId: 'm', lineId: 'new', speakerKey: 'spk_1', who: { kind: 'name', name: 'Olga' } }]);
        expect([isOpen(), messages.length]).toEqual([false, 1]);
      });
    }

    test('new speakers above the old lines are not taken for those of the lines', async () => {
      await open([boris, second]);
      search();
      // The page has begun to read everything again
      await readAgain([]);
      expect(labels()[0]).toBe('Hanna00:30');
      type('Olga');
      await save();
      expect(asked[0]).toEqual(['name_meeting_speaker', { meetingId: 'm', lineId: 'a', speakerKey: 'spk_1', who: { kind: 'name', name: 'Olga' } }]);
      expect(messages).toEqual([CHANGED] as any);
    });

    test('neither are old speakers above the new lines', async () => {
      await open([boris, second]);
      search();
      // They come a moment later than the lines
      const speakers = await rust.speakers;
      let come!: () => void;
      rust.speakers = new Promise((done) => { come = () => done(speakers); });
      await readAgain([line('new', 'spk_0'), line('new 2', 'spk_1')]);
      expect(labels()[0]).toBe('Boris00:30');
      turn(1, true);
      type('Olga');
      await save();
      expect(messages).toEqual([CHANGED] as any);
      await settled(come);
      expect(labels()[0]).toBe('Hanna00:30');
    });
  });

  test('sends a line that is loaded, also about somebody whose lines come later in a long text', async () => {
    segments = [line('a', 'spk_0')];
    await open([boris, second]);
    does.name_meeting_speaker = () => [boris, named('spk_1', 'Olga', 'olga')];
    type('Olga');
    await save();
    expect(asked).toEqual([['name_meeting_speaker', { meetingId: 'm', lineId: 'a', speakerKey: 'spk_1', who: { kind: 'name', name: 'Olga' } }]]);
  });

  test('after another error the user keeps their place in the text', async () => {
    const read = mock(async () => {});
    textChanged = read;
    await open([boris, second]);
    does.name_meeting_speaker = () => { throw 'The speaker could not be named.'; };
    type('Olga');
    await save();
    expect([isOpen(), field().value, read.mock.calls.length]).toEqual([true, 'Olga', 0]);
  });

  test('knows the words with which Rust says that the text is another one', async () => {
    const source = await Bun.file(new URL('../../src-tauri/src/diarization/commands.rs', import.meta.url)).text();
    expect(source).toContain(`const DOES_NOT_FIT: &str = "${CHANGED_MEANWHILE}";`);
  });

  test('looks again after a merge that has not worked, as after every other answer', async () => {
    await open([boris, second]);
    does.merge_meeting_speakers = () => { rust.speakers = [boris, named('spk_1', 'Olga', 'olga')]; throw 'Database is locked'; };
    await press('Boris');
    expect(messages).toEqual([['error', 'Could not put the speakers together', { description: 'Database is locked' }]]);
    expect([isOpen(), labels()]).toEqual([true, ['Boris00:30', 'Olga00:30']]);
  });

  test('closes the window if the speakers are found anew: its key is somebody else now', async () => {
    await open([boris, second]);
    type('Olga');
    tick();
    const isUntouched = () => [isOpen(), field().value, box().checked];
    // More of the text
    await readAgain([...segments, line('c', 'spk_0')]);
    expect(isUntouched()).toEqual([true, 'Olga', true]);
    // As after a change in the text, which is read again from its beginning
    const before = segments;
    await readAgain([]);
    await readAgain(before);
    await emit('voices-changed');
    expect(isUntouched()).toEqual([true, 'Olga', true]);
    // They can speak as long as those before them
    rust.speakers = [boris, named('spk_1', 'Anna', 'anna')];
    await readAgain([]);
    await readAgain([line('d', 'spk_0'), line('e', 'spk_1')]);
    expect([isOpen(0), isOpen(1)]).toEqual([false, false]);
    turn(1, true);
    expect([field().value, box().checked]).toEqual(['Anna', false]);
  });
});
