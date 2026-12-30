import React from 'react';
import { afterAll, beforeEach, describe, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';
import type { Person, Who } from '../../src/lib/people';
import type { MeetingSpeaker } from '../../src/lib/speakers';

const originalCore = { ...await import('@tauri-apps/api/core') };
const originalSonner = { ...await import('sonner') };
/** Parts of the page around the speakers, which need more of the app, and the window, which needs a document */
const parts = ['../../src/components/MeetingDetails/SpeakerOffer', '../../src/components/MeetingDetails/SpeakerProgress', '../../src/components/ui/popover'];
const originalParts = await Promise.all(parts.map(async (path) => ({ ...await import(path) })));
afterAll(() => {
  mock.module('@tauri-apps/api/core', () => originalCore);
  mock.module('sonner', () => originalSonner);
  parts.forEach((path, index) => mock.module(path, () => originalParts[index]));
});

const invoke = mock(async (_command: string, _args?: unknown): Promise<unknown> => []);
mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
const showError = mock((_text: string, _more?: unknown) => {});
mock.module('sonner', () => ({ ...originalSonner, toast: { ...originalSonner.toast, error: showError } }));
const Popover = ({ children }: { open: boolean; onOpenChange: (open: boolean) => void; children: React.ReactNode }) => children;
const Shown = ({ children }: { children: React.ReactNode }) => children;
mock.module(parts[0], () => ({ SpeakerOffer: () => null }));
mock.module(parts[1], () => ({ SpeakerProgress: () => null }));
mock.module(parts[2], () => ({ Popover, PopoverTrigger: Shown, PopoverContent: Shown }));

const { LIVE_SPEAKERS, liveSpeakers, speakerColor, speakerName, speakersOf, textWithSpeaker, withLiveSpeaker } = await import('../../src/lib/speakers');
const { SpeakerBar, SpeakerEditor } = await import('../../src/components/MeetingDetails/SpeakerBar');
const { TranscriptPanel } = await import('../../src/components/MeetingDetails/TranscriptPanel');
const { VirtualizedTranscriptView } = await import('../../src/components/VirtualizedTranscriptView');
const { useMeetingSpeakers } = await import('../../src/hooks/useMeetingSpeakers');
const { usePeople } = await import('../../src/hooks/usePeople');
const { isPerson, PeopleAPI } = await import('../../src/lib/people');

const anna = { key: 'spk_0', name: 'Anna', seconds: 90, person_id: 'person-a' };
const second = { key: 'spk_1', name: null, seconds: 30, person_id: null };

beforeEach(() => {
  invoke.mockReset();
  invoke.mockImplementation(async () => []);
  showError.mockReset();
});

describe('speaker names', () => {
  test('uses the given name or a numbered default', () => {
    expect(speakerName('spk_0', [anna, second])).toBe('Anna');
    expect(speakerName('spk_1', [anna, second])).toBe('Speaker 2');
    expect(speakerName('spk_4', [])).toBe('Speaker 5');
  });

  test('gives neighbouring speakers different colors', () => {
    const colors = Array.from({ length: 10 }, (_, i) => speakerColor(`spk_${i}`));
    expect(new Set(colors).size).toBe(10);
    expect(speakerColor('spk_10')).toBe(colors[0]);
  });

  test('puts the name before the text for copying and summaries', () => {
    expect(textWithSpeaker({ text: 'Hello', speaker: 'spk_0' }, [anna])).toBe('Anna: Hello');
    expect(textWithSpeaker({ text: 'Hello', speaker: 'spk_1' }, [anna])).toBe('Speaker 2: Hello');
    expect(textWithSpeaker({ text: 'Hello' }, [anna])).toBe('Hello');
  });

  test('loads names only for transcripts with speakers and survives a failure', async () => {
    expect(await speakersOf('m', [{}, { speaker: null }])).toEqual([]);
    expect(invoke).not.toHaveBeenCalled();

    invoke.mockImplementation(async () => [anna]);
    expect(await speakersOf('m', [{ speaker: 'spk_0' }])).toEqual([anna]);
    expect(invoke).toHaveBeenCalledWith('get_meeting_speakers', { meetingId: 'm' });

    invoke.mockImplementation(async () => { throw new Error('Database unavailable'); });
    expect(await speakersOf('m', [{ speaker: 'spk_0' }])).toEqual([]);
  });
});

describe('sides of a running recording', () => {
  const names = (...sources: Array<string | undefined>) => (
    liveSpeakers(sources.map((source) => ({ source }))).map((key) => key && speakerName(key, LIVE_SPEAKERS))
  );

  test('are told apart as soon as the computer has played a voice', () => {
    expect(names('microphone', 'system', 'both', 'microphone')).toEqual(['You', 'Others', 'You and others', 'You']);
    // Everybody in a room speaks into the same microphone
    expect(names('microphone', 'microphone')).toEqual([undefined, undefined]);
  });

  test('stay open when nobody knows', () => {
    expect(names('system', 'Audio', undefined)).toEqual(['Others', undefined, undefined]);
  });

  test('the others get numbers if they are told apart, and only on their own lines', () => {
    const lines = ['microphone', 'system', 'system', 'both', 'system'].map((source, index) => ({ source, sequence_id: index + 1 }));
    const shown = (voices: Record<number, number>) => liveSpeakers(lines, voices).map((key) => speakerName(key!, LIVE_SPEAKERS));
    let voices = withLiveSpeaker({}, { sequence_id: 2, voice: 1, joined: [] });
    voices = withLiveSpeaker(voices, { sequence_id: 3, voice: 2, joined: [] });
    expect(shown(voices)).toEqual(['You', 'Speaker 1', 'Speaker 2', 'You and others', 'Others']);
    // The second voice was the first one after all
    voices = withLiveSpeaker(voices, { sequence_id: 5, voice: null, joined: [[2, 1]] });
    expect(shown(voices)).toEqual(['You', 'Speaker 1', 'Speaker 1', 'You and others', 'Others']);
    expect(shown({ ...voices, 1: 3, 4: 3 })).toEqual(shown(voices));
    // Everybody has a color
    expect(new Set(LIVE_SPEAKERS.map(({ key }) => speakerColor(key))).size).toBe(10);
  });
});

const textOf = (node: ReactTestInstance | string): string => (typeof node === 'string' ? node : node.children.map(textOf).join(''));
const person = (id: string, name: string, meetings: number): Person => ({ id, name, meetings, seconds: 60, last: null });
const named = (key: string, name: string, person_id: string | null): MeetingSpeaker => ({ key, name, seconds: 30, person_id });

/** What the user does in the window of a speaker */
const windowIn = (root: () => ReactTestInstance) => {
  const field = () => root().findByType('input').props;
  /** Without the one that saves */
  const buttons = () => root().findAllByType('button').filter(({ props }) => props.type === 'button');
  const options = () => root().findAll(({ type, props }) => typeof type === 'string' && props.role === 'option');
  return {
    field, buttons, options,
    type: (value: string) => { act(() => field().onChange({ target: { value } })); },
    save: () => act(async () => root().findByType('form').props.onSubmit({ preventDefault() {} })),
    press: (label: string) => act(async () => buttons().find((button) => textOf(button) === label)!.props.onClick()),
    /** Name and what is said about it */
    offered: () => options().map(({ children }) => children.map(textOf)),
    choose: (index: number) => act(async () => options()[index].props.onClick()),
    shown: () => textOf(root()),
  };
};

describe('editing speakers', () => {
  const people = [person('person-h', 'Hanna', 12), person('person-a', 'Anna', 3), person('person-i', 'Ivan', 1), person('person-b', 'Boris', 2)];

  let view: ReactTestRenderer;
  const answers: Who[] = [];
  const renamed: Array<[string, string]> = [];
  const merged: string[] = [];
  let closed = 0;
  beforeEach(() => {
    answers.length = renamed.length = merged.length = closed = 0;
  });

  type Editor = React.ComponentProps<typeof SpeakerEditor>;
  const editor = (props: Partial<Editor>) => (
    <SpeakerEditor
      isBusy={false} speaker={second} speakers={[anna, second]} attendees={[]}
      onName={(who) => { answers.push(who); }} onRenamePerson={(id, name) => { renamed.push([id, name]); }}
      onMerge={(key) => { merged.push(key); }} onClose={() => { closed += 1; }} {...props}
    />
  );
  const open = (props: Partial<Editor>) => { act(() => { view = create(editor(props)); }); };
  const { field, buttons, options, type, save, press, offered, choose, shown } = windowIn(() => view.root);

  test('saves a name and merges with another speaker', async () => {
    open({});
    type(' Boris ');
    await save();
    expect(answers).toEqual([{ kind: 'name', name: 'Boris' }]);
    expect(buttons().map(textOf)).toEqual(['Anna']);
    await press('Anna');
    expect(merged).toEqual(['spk_0']);
  });

  test('offers the invited people, but sets no name by itself', async () => {
    open({ attendees: ['Anna', 'Boris', 'Vera'] });
    // Anna has spoken as somebody else
    expect(offered()).toEqual([['Boris', 'invited'], ['Vera', 'invited']]);
    expect(field().value).toBe('');
    expect(answers).toEqual([]);
    type('ve');
    expect(offered()).toEqual([['Vera', 'invited']]);
    await choose(0);
    expect(answers).toEqual([{ kind: 'name', name: 'Vera' }]);
  });

  test('offers people whose name has the typed letters, and then the invited who are nobody yet', async () => {
    open({ people, attendees: ['Vera', 'Joan', 'hanna'] });
    // Whoever is expected is offered at once
    expect(offered()).toEqual([['Hanna', '12 meetings'], ['Vera', 'invited'], ['Joan', 'invited']]);
    type('AN');
    // Anna is in this meeting already
    expect(offered()).toEqual([['Hanna', '12 meetings'], ['Ivan', '1 meeting'], ['Joan', 'invited']]);
    await choose(1);
    expect(answers).toEqual([{ kind: 'person', id: 'person-i' }]);
    type('xyz');
    expect(offered()).toEqual([]);
    expect(field()['aria-expanded']).toBe(false);
  });

  test('offers at most six people, and tells two with one name apart', async () => {
    const many = Array.from({ length: 7 }, (_, index) => person(`person-${index}`, `Maria ${index}`, 1));
    open({ people: [...many, person('person-m', 'Maria', 4), person('person-n', 'Maria', 0)] });
    type('maria');
    // Otherwise nobody could ever get to them
    expect(offered()).toEqual([
      ['Maria', '4 meetings'], ['Maria', 'no meetings'], ['Maria 0', '1 meeting'], ['Maria 1', '1 meeting'], ['Maria 2', '1 meeting'], ['Maria 3', '1 meeting'],
    ]);
    await choose(1);
    expect(answers).toEqual([{ kind: 'person', id: 'person-n' }]);
  });

  test('saves a known or a new name of a speaker who is nobody yet', async () => {
    open({ people });
    for (const name of ['boris ', 'Vera', 'You']) {
      type(name);
      await save();
    }
    expect(answers).toEqual([{ kind: 'name', name: 'boris' }, { kind: 'name', name: 'Vera' }, { kind: 'name', name: 'You' }]);
    expect(closed).toBe(0);
  });

  test('takes a name away, but does nothing if it was not changed', async () => {
    const speaker = named('spk_1', ' Boris ', 'person-b');
    open({ people, speaker, speakers: [anna, speaker] });
    await save();
    type('Boris');
    await save();
    expect([answers.length, closed]).toEqual([0, 2]);
    type('  ');
    await save();
    expect(answers).toEqual([{ kind: 'nobody' }]);
    open({ people });
    await save();
    expect([answers.length, closed]).toEqual([1, 3]);
  });

  test('a name that is only text makes somebody of the speaker when it is saved as it is', async () => {
    // As after a person was deleted
    const saveAsItIs = async (name: string | null, personId: string | null, known: Person[] | undefined) => {
      const speaker = { ...second, name, person_id: personId };
      open({ people: known, speaker, speakers: [anna, speaker] });
      await save();
      return [answers.splice(0), closed];
    };
    expect(await saveAsItIs(' Vera ', null, people)).toEqual([[{ kind: 'name', name: 'Vera' }], 0]);
    // Also if somebody has this name
    expect(await saveAsItIs('Boris', null, people)).toEqual([[{ kind: 'name', name: 'Boris' }], 0]);
    // Whoever opens the window and saves by habit changes nothing: somebody already, nobody, and no name
    for (const [name, personId] of [['Boris', 'person-b'], ['Gone', 'person-x'], ['You', null], ['speaker 7', null], [null, null]] as const) {
      const before = closed;
      expect(await saveAsItIs(name, personId, people)).toEqual([[], before + 1]);
    }
    // In a dictation a name is only text, and without the list nobody knows
    expect(await saveAsItIs('Vera', null, undefined)).toEqual([[], 6]);
  });

  test('offers nobody for an emptied field, only who was invited', () => {
    const speaker = named('spk_1', 'Boris', 'person-b');
    open({ people, speaker, speakers: [anna, speaker], attendees: ['Vera', 'Ivan'] });
    for (const nothing of ['', '  ']) {
      type(nothing);
      expect(offered()).toEqual([['Ivan', '1 meeting'], ['Vera', 'invited']]);
    }
  });

  test('a long name is shortened, and the button still tells all of it', () => {
    const long = named('spk_2', 'Maria Konstantinopolskaya-Oberhausen von der Heide', 'person-m');
    open({ people, speakers: [anna, second, long] });
    const button = buttons().find(({ props }) => props.title === long.name)!;
    expect(textOf(button)).toBe(long.name!);
    expect(button.props.className).toContain('max-w-full');
    expect(button.findByType('span').props.className).toContain('truncate');
  });

  test('somebody else can have a known name', async () => {
    open({ people });
    type('Vera');
    expect(buttons().map(textOf)).toEqual(['Anna']);
    type(' Hanna ');
    await press('Another person called Hanna');
    expect(answers).toEqual([{ kind: 'new', name: 'Hanna' }]);
    // Two people with one name were taken for one
    const speaker = named('spk_1', 'Boris', 'person-b');
    open({ people, speaker, speakers: [anna, speaker] });
    await press('Another person called Boris');
    expect(answers[1]).toEqual({ kind: 'new', name: 'Boris' });
  });

  test('asks whether a new name corrects a person, and does nothing before the answer', async () => {
    const speaker = named('spk_1', 'Boris', 'person-b');
    open({ people, speaker, speakers: [anna, speaker], attendees: ['Vera'] });
    type('Borys');
    expect(shown()).not.toContain('Is Borys');
    await save();
    await save();
    expect(shown()).toContain('Boris is in 2 meetings. Is Borys the right name, or somebody else?');
    expect(shown()).toContain('Summaries that are written already keep the old name.');
    expect(buttons().map(textOf)).toEqual(['Rename everywhere', 'Somebody else']);
    expect([answers, renamed, closed]).toEqual([[], [], 0]);
    await press('Rename everywhere');
    expect([answers, renamed]).toEqual([[], [['person-b', 'Borys']]]);
    await press('Somebody else');
    expect(answers).toEqual([{ kind: 'new', name: 'Borys' }]);
    // Another name is another question
    type('Vera');
    expect(shown()).not.toContain('Rename everywhere');
    await choose(0);
    expect(field().value).toBe('Vera');
    expect(shown()).toContain('Is Vera the right name, or somebody else?');
    expect(answers).toHaveLength(1);
  });

  test('asks also if only the capitals are new, but not for a known name or one that is nobody', async () => {
    const speaker = named('spk_1', 'boris', 'person-b');
    // Rust would not take the other one either: the name is still the same
    open({ people: [person('person-b', 'boris', 2), person('person-c', 'Boris', 1), person('person-h', 'Hanna', 12)], speaker, speakers: [anna, speaker] });
    type('Boris');
    await save();
    expect(shown()).toContain('boris is in 2 meetings. Is Boris the right name, or somebody else?');
    // Otherwise "Somebody else" would make a third one
    expect(offered()).toEqual([['Boris', '1 meeting']]);
    expect(answers).toEqual([]);
    await choose(0);
    expect(answers.splice(0)).toEqual([{ kind: 'person', id: 'person-c' }]);
    for (const name of ['hanna', 'You', 'Speaker 7']) {
      type(name);
      await save();
    }
    expect(answers).toEqual([{ kind: 'name', name: 'hanna' }, { kind: 'name', name: 'You' }, { kind: 'name', name: 'Speaker 7' }]);
  });

  test('asks no more if the person is gone, and offers the others', async () => {
    const speaker = named('spk_1', 'Boris', 'person-b');
    const props = { people, speaker, speakers: [anna, speaker] };
    open(props);
    type('Han');
    await save();
    expect(shown()).toContain('Rename everywhere');
    expect(offered()).toEqual([]);
    act(() => { view.update(editor({ ...props, people: people.filter(({ id }) => id !== 'person-b') })); });
    expect(shown()).not.toContain('Rename everywhere');
    expect(field().value).toBe('Han');
    expect(offered()).toEqual([['Hanna', '12 meetings']]);
  });

  test('offers the other people with the name that a speaker has', async () => {
    const two = [person('person-c', 'boris', 5), ...people];
    const speaker = named('spk_1', 'Boris', 'person-b');
    open({ people: two, speaker, speakers: [anna, speaker], attendees: ['Vera', 'Hanna'] });
    expect(offered()).toEqual([['boris', '5 meetings'], ['Hanna', '12 meetings'], ['Vera', 'invited']]);
    await choose(0);
    expect(answers).toEqual([{ kind: 'person', id: 'person-c' }]);
    // The name is only text, because the person was deleted
    const text = named('spk_1', 'Boris', null);
    open({ people: two, speaker: text, speakers: [anna, text] });
    expect(offered()).toEqual([['boris', '5 meetings'], ['Boris', '2 meetings']]);
    // Not if that one speaks here too
    open({ people: two, speaker, speakers: [anna, speaker, named('spk_2', 'boris', 'person-c')] });
    expect(offered()).toEqual([]);
  });

  test('says before it is saved that a name joins two speakers', async () => {
    const speaker = named('spk_1', 'Boris', 'person-b');
    const joins = 'Anna is in this meeting already. Both become one speaker, and this cannot be undone.';
    open({ people, speaker, speakers: [anna, speaker] });
    expect(shown()).not.toContain(joins);
    type('anna ');
    expect(shown()).toContain(joins);
    await save();
    expect(answers).toEqual([{ kind: 'name', name: 'anna' }]);
    type('Hanna');
    expect(shown()).not.toContain('Both become one speaker');
    // Exactly this name comes first, wherever that person was
    open({ people: [person('person-x', 'ANNA', 1), ...people] });
    type('ANNA');
    expect(shown()).not.toContain('Both become one speaker');
    // The other one with this name is chosen, and that joins nobody
    open({ people: [person('person-x', 'ANNA', 1), ...people] });
    type('Anna');
    expect(shown()).toContain(joins);
    act(() => field().onKeyDown({ key: 'ArrowDown', nativeEvent: {}, preventDefault() {} }));
    expect(shown()).not.toContain(joins);
    answers.length = 0;
    // The button does the same as Return
    await save();
    expect(answers).toEqual([{ kind: 'person', id: 'person-x' }]);
    // It is also true before the people are loaded
    open({ people: undefined });
    type('anna');
    expect(shown()).toContain(joins);
    // The name was not changed, and that joins nobody
    const text = named('spk_1', 'Anna', null);
    open({ people, speaker: text, speakers: [anna, text] });
    type('anna');
    expect(shown()).not.toContain('Both become one speaker');
  });

  test('offers first to put two speakers together who are one person', async () => {
    const again = named('spk_1', 'Anna', 'person-a');
    open({ people, speaker: again, speakers: [anna, again, named('spk_2', 'Boris', 'person-b')] });
    expect(shown()).toContain('Another speaker is Anna too. Putting both together cannot be undone.');
    expect(buttons().map(textOf)).toEqual(['Put both together', 'Another person called Anna', 'Boris']);
    await press('Put both together');
    expect(merged).toEqual(['spk_0']);
    expect(answers).toEqual([]);
  });

  test('knows no people in a dictation, and while they are not loaded', async () => {
    const speaker = named('spk_1', 'Boris', 'person-b');
    open({ people: undefined, speaker, speakers: [anna, speaker] });
    type('Hanna');
    expect(offered()).toEqual([]);
    expect(buttons().map(textOf)).toEqual(['Anna']);
    await save();
    type('Vera');
    await save();
    type('');
    await save();
    expect(answers).toEqual([{ kind: 'name', name: 'Hanna' }, { kind: 'name', name: 'Vera' }, { kind: 'nobody' }]);
  });

  test('the arrow keys choose a suggestion, and Return takes it', async () => {
    const list = { people, attendees: ['Joan'] };
    open(list);
    type('an');
    let isTaken = false;
    const key = async (name: string, isComposing = false) => {
      isTaken = false;
      await act(async () => field().onKeyDown({ key: name, nativeEvent: { isComposing }, preventDefault() { isTaken = true; } }));
    };
    /** What was not taken goes to the form */
    const pressReturn = async () => {
      await key('Enter');
      if (!isTaken) await save();
    };
    const chosen = () => options().filter(({ props }) => props['aria-selected']).map(({ children }) => textOf(children[0]));
    /** The field says it to a screen reader */
    const said = () => options().filter(({ props }) => props.id === field()['aria-activedescendant']).map(({ children }) => textOf(children[0]));
    expect([field().role, field()['aria-expanded']]).toEqual(['combobox', true]);
    // Nothing is chosen, so Return saves
    expect(chosen()).toEqual([]);
    await pressReturn();
    expect(answers.splice(0)).toEqual([{ kind: 'name', name: 'an' }]);
    for (const [name, now] of [['ArrowDown', 'Hanna'], ['ArrowDown', 'Ivan'], ['ArrowDown', 'Joan'], ['ArrowDown', 'Joan'], ['ArrowUp', 'Ivan']]) {
      await key(name);
      expect([isTaken, chosen(), said()]).toEqual([true, [now], [now]]);
    }
    // Return ends a word of an input method
    await key('Enter', true);
    // The window takes Escape and closes
    await key('Escape');
    expect([isTaken, answers]).toEqual([false, []]);
    // The list was loaded again and has another order
    act(() => { view.update(editor({ ...list, people: [people[2], people[0]] })); });
    expect(chosen()).toEqual(['Ivan']);
    await pressReturn();
    expect(answers.splice(0)).toEqual([{ kind: 'person', id: 'person-i' }]);
    // Typing goes back to the field, and so does the arrow above the first one
    type('ann');
    expect(chosen()).toEqual([]);
    await key('ArrowDown');
    await key('ArrowUp');
    expect(chosen()).toEqual([]);
    await pressReturn();
    expect(answers).toEqual([{ kind: 'name', name: 'ann' }]);
  });
});

describe('the window of a speaker', () => {
  const speaker = named('spk_1', 'Boris', 'person-b');
  const people = [person('person-h', 'Hanna', 12), person('person-b', 'Boris', 2)];
  const asked: unknown[] = [];
  /** Whether the next one works, when the test says so */
  let answer: () => Promise<boolean>;
  const ask = (name: string) => (...args: unknown[]) => { asked.push([name, ...args]); return answer(); };
  let view: ReactTestRenderer;
  const popover = (index: number) => view.root.findAllByType(Popover)[index];
  const isOpen = () => view.root.findAllByType(Popover).map(({ props }) => props.open);
  const turn = (index: number, open: boolean) => act(() => popover(index).props.onOpenChange(open));
  const { field, buttons, type, save, press, shown } = windowIn(() => popover(1));
  const bar = (speakers: MeetingSpeaker[], known: Person[]) => (
    <SpeakerBar speakers={speakers} people={known} onName={ask('name')} onRenamePerson={ask('rename')} onMerge={ask('merge')} />
  );
  const draw = (speakers: MeetingSpeaker[], known: Person[]) => act(() => view.update(bar(speakers, known)));

  beforeEach(() => {
    asked.length = 0;
    answer = async () => true;
    act(() => { view = create(bar([anna, speaker], people)); });
    turn(1, true);
  });

  test('takes nothing more while it fades away, and is ready when it is opened again', async () => {
    type('Hanna');
    await press('Another person called Hanna');
    expect(isOpen()).toEqual([false, false]);
    // It can still be clicked for a moment
    await press('Another person called Hanna');
    await press('Anna');
    await save();
    expect(asked).toEqual([['name', 'spk_1', { kind: 'new', name: 'Hanna' }]]);
    turn(1, true);
    await press('Anna');
    expect(asked[1]).toEqual(['merge', 'spk_1', 'spk_0']);
    expect(isOpen()).toEqual([false, false]);
  });

  test('takes one answer, also if the next click comes before the next render', async () => {
    type('Hanna');
    /** Those of the window as it is drawn now */
    const [other, merge] = ['Another person called Hanna', 'Anna'].map((label) => buttons().find((button) => textOf(button) === label)!.props.onClick);
    const submit = popover(1).findByType('form').props.onSubmit;
    await act(async () => {
      for (const click of [other, other, merge]) click();
      submit({ preventDefault() {} });
      // The answer is there, and the window is still drawn as before
      await new Promise((next) => { setTimeout(next); });
      for (const click of [other, merge]) click();
    });
    expect(asked).toEqual([['name', 'spk_1', { kind: 'new', name: 'Hanna' }]]);
    expect(isOpen()).toEqual([false, false]);
  });

  test('begins anew when it is opened again, also while it still fades away', async () => {
    type('Borys');
    await save();
    await press('Somebody else');
    expect([isOpen()[1], asked]).toEqual([false, [['name', 'spk_1', { kind: 'new', name: 'Borys' }]]]);
    // What was there can still be read
    expect(shown()).toContain('Boris is in 2 meetings.');
    draw([anna, named('spk_1', 'Borys', 'person-n')], [...people, person('person-n', 'Borys', 1)]);
    turn(1, true);
    expect(field().value).toBe('Borys');
    expect(shown()).not.toContain('the right name');
    // Without an answer it does so too
    type('Hanna');
    turn(1, false);
    turn(1, true);
    expect(field().value).toBe('Borys');
  });

  test('sends nothing twice if it was closed and opened again before the answer', async () => {
    let finish!: (isDone: boolean) => void;
    answer = () => new Promise((done) => { finish = done; });
    const button = () => popover(1).findAllByType('button').find((one) => textOf(one) === 'Save')!.props;
    type('Hanna');
    await save();
    turn(1, false);
    turn(1, true);
    type('Hanna');
    expect(button().disabled).toBe(true);
    await save();
    await press('Another person called Hanna');
    expect(asked).toHaveLength(1);
    await act(async () => finish(false));
    expect([button().disabled, isOpen()[1], field().value]).toEqual([false, true, 'Hanna']);
    await save();
    expect(asked).toHaveLength(2);
  });

  test('stays open with what was typed if something did not work', async () => {
    const answers: Array<[string, () => Promise<unknown>]> = [
      ['Hanna', save], ['Hanna', () => press('Another person called Hanna')], ['Hanna', () => press('Anna')],
      ['Borys', async () => { await save(); await press('Rename everywhere'); }], ['Borys', () => press('Somebody else')],
    ];
    answer = async () => false;
    for (const [name, give] of answers) {
      if (field().value !== name) type(name);
      await give();
      expect([isOpen()[1], field().value]).toEqual([true, name]);
    }
    expect(asked).toHaveLength(answers.length);
    answer = async () => true;
    await press('Somebody else');
    expect(isOpen()).toEqual([false, false]);
  });

  test('closes no other one when an answer comes late', async () => {
    const finish: Array<(isDone: boolean) => void> = [];
    answer = () => new Promise((done) => { finish.push(done); });
    type('Hanna');
    await save();
    turn(1, false);
    turn(0, true);
    await act(async () => finish[0](true));
    expect(isOpen()).toEqual([true, false]);
    // Also not the same one, if the user has opened it again
    turn(0, false);
    turn(1, true);
    type('Hanna');
    await save();
    turn(1, false);
    turn(1, true);
    await act(async () => finish[1](true));
    expect(isOpen()).toEqual([false, true]);
  });
});

describe('speakers and people', () => {
  const boris: Person = { id: 'person-b', name: 'Boris', meetings: 1, seconds: 30, last: null };

  test('the page gives its people to the window of a speaker, which closes after an answer', async () => {
    const asked: unknown[] = [];
    const ask = (name: string) => async (...args: unknown[]) => { asked.push([name, ...args]); return true; };
    const speaker = { ...second, name: 'Ana', person_id: 'person-c' };
    const page = (people: Person[] | null) => (
      <TranscriptPanel
        meetingId="m" title="Weekly" isShort={false} segments={[]} speakers={[anna, speaker]} people={people}
        onNameSpeaker={ask('name')} onRenamePerson={ask('rename')} onMergeSpeakers={ask('merge')}
        isLoading={false} error={null} onRetry={async () => {}} hasMore={false} isLoadingMore={false} loadMoreFailed={false}
        totalCount={0} loadedCount={0} onLoadMore={() => {}} heardId={null} shownId={null}
      />
    );
    const people = [boris, { ...boris, id: 'person-c', name: 'Ana' }];
    let view!: ReactTestRenderer;
    await act(async () => { view = create(page(null)); });
    const popover = () => view.root.findAllByType(Popover)[1].props;
    const editor = () => view.root.findAllByType(SpeakerEditor)[1].props;
    expect(editor().people).toBeUndefined();
    await act(async () => { view.update(page(people)); });
    expect(editor().people).toEqual(people);

    const answers = [
      () => editor().onName({ kind: 'person', id: 'person-b' }), () => editor().onRenamePerson('person-c', 'Anna'),
      () => editor().onMerge('spk_0'), () => editor().onClose(),
    ];
    for (const answer of answers) {
      act(() => popover().onOpenChange(true));
      expect(popover().open).toBe(true);
      await act(async () => { await answer(); });
      expect(popover().open).toBe(false);
    }
    expect(asked).toEqual([['name', 'spk_1', { kind: 'person', id: 'person-b' }], ['rename', 'person-c', 'Anna'], ['merge', 'spk_1', 'spk_0']]);
  });

  test('the page gives the line that the address leads to to the text', () => {
    let view!: ReactTestRenderer;
    act(() => {
      view = create(
        <TranscriptPanel
          meetingId="m" title="Weekly" isShort={false} segments={[]} speakers={[]} people={null}
          onNameSpeaker={async () => true} onRenamePerson={async () => true} onMergeSpeakers={async () => true}
          isLoading={false} error={null} onRetry={async () => {}} hasMore={false} isLoadingMore={false} loadMoreFailed={false}
          totalCount={0} loadedCount={0} onLoadMore={() => {}} heardId="heard" shownId="shown"
        />
      );
    });
    const { heardId, shownId } = view.root.findByType(VirtualizedTranscriptView).props;
    expect([heardId, shownId]).toEqual(['heard', 'shown']);
  });

  test('reloads the transcript after a merge, and after a name only if it joins two speakers', async () => {
    const onTranscriptsChanged = mock(async () => {});
    const transcripts: unknown[] = [];
    let named: MeetingSpeaker[] = [anna, { ...second, name: 'Boris', person_id: 'person-b' }];
    let hook!: ReturnType<typeof useMeetingSpeakers>;
    const Probe = () => {
      hook = useMeetingSpeakers('m', transcripts, onTranscriptsChanged);
      return null;
    };
    invoke.mockImplementation(async (command: string) => (
      command === 'get_meeting_speakers' ? [anna, second]
        : command === 'name_meeting_speaker' ? named
          : command === 'get_people' ? [] : [anna]
    ));
    await act(async () => { create(<Probe />); });
    expect(hook.speakers).toEqual([anna, second]);

    await act(async () => { await hook.name('spk_1', { kind: 'person', id: 'person-b' }); });
    expect(invoke).toHaveBeenCalledWith('name_meeting_speaker', {
      meetingId: 'm', speakerKey: 'spk_1', who: { kind: 'person', id: 'person-b' },
    });
    expect(hook.speakers[1].name).toBe('Boris');
    named = [anna, second];
    await act(async () => { await hook.name('spk_1', { kind: 'nobody' }); });
    expect(onTranscriptsChanged).not.toHaveBeenCalled();

    // Anna is in this meeting already, so her lines and these belong together now
    named = [anna];
    await act(async () => { await hook.name('spk_1', { kind: 'name', name: 'Anna' }); });
    expect(hook.speakers).toEqual([anna]);
    expect(onTranscriptsChanged).toHaveBeenCalledTimes(1);

    await act(async () => { await hook.merge('spk_1', 'spk_0'); });
    expect(invoke).toHaveBeenCalledWith('merge_meeting_speakers', {
      meetingId: 'm', fromKey: 'spk_1', intoKey: 'spk_0',
    });
    expect(hook.speakers).toEqual([anna]);
    expect(onTranscriptsChanged).toHaveBeenCalledTimes(2);
  });

  test('somebody new is known at once, and whoever is gone is not offered again', async () => {
    let known: Person[] = [];
    let isGone = false;
    let hook!: ReturnType<typeof useMeetingSpeakers>;
    const Probe = () => { hook = useMeetingSpeakers('m', null); return null; };
    invoke.mockImplementation(async (command: string) => {
      if (command === 'get_people') return known;
      if (command === 'name_meeting_speaker' && isGone) throw 'This person is not in the catalogue any more.';
      return [anna, second];
    });
    await act(async () => { create(<Probe />); });
    expect(hook.people).toEqual([]);
    known = [boris];
    await act(async () => { await hook.name('spk_1', { kind: 'name', name: 'Boris' }); });
    expect(hook.people).toEqual([boris]);
    // Another speaker took over what Boris said
    known = [{ ...boris, meetings: 0 }];
    await act(async () => { await hook.merge('spk_1', 'spk_0'); });
    expect(hook.people?.[0].meetings).toBe(0);
    expect(showError).not.toHaveBeenCalled();

    [known, isGone] = [[], true];
    let isDone: boolean | undefined;
    await act(async () => { isDone = await hook.name('spk_1', { kind: 'person', id: 'person-b' }); });
    expect(isDone).toBe(false);
    expect(showError.mock.calls).toEqual([['This person is not in the catalogue any more.']]);
    expect(hook.people).toEqual([]);
    expect(hook.speakers).toEqual([anna, second]);
  });

  test('a new name of a person is on all speakers of the meeting', async () => {
    let name = 'Ana';
    let hook!: ReturnType<typeof useMeetingSpeakers>;
    const Probe = () => { hook = useMeetingSpeakers('m', null); return null; };
    invoke.mockImplementation(async (command: string, args?: any) => {
      if (command === 'rename_person') name = args.name;
      if (command === 'get_meeting_speakers') return ['spk_0', 'spk_1'].map((key) => ({ ...anna, key, name }));
      return [{ ...boris, id: 'person-a', name }];
    });
    await act(async () => { create(<Probe />); });
    expect(hook.speakers.map((speaker) => speaker.name)).toEqual(['Ana', 'Ana']);
    await act(async () => { await hook.renamePerson('person-a', 'Anna'); });
    expect(invoke).toHaveBeenCalledWith('rename_person', { id: 'person-a', name: 'Anna' });
    expect(hook.speakers.map((speaker) => speaker.name)).toEqual(['Anna', 'Anna']);
    expect(hook.people?.[0].name).toBe('Anna');
  });

  test('says whether a change has worked', async () => {
    let isBroken = false;
    let hook!: ReturnType<typeof useMeetingSpeakers>;
    const Probe = () => { hook = useMeetingSpeakers('m', null); return null; };
    invoke.mockImplementation(async (command: string) => {
      if (isBroken) throw `${command} does not work`;
      return command === 'get_meeting_speakers' ? [anna, second] : [];
    });
    await act(async () => { create(<Probe />); });
    const results = async () => {
      let all: boolean[] = [];
      await act(async () => {
        all = [await hook.name('spk_1', { kind: 'nobody' }), await hook.renamePerson('person-a', 'Hanna'), await hook.merge('spk_1', 'spk_0')];
      });
      return all;
    };
    expect(await results()).toEqual([true, true, true]);
    isBroken = true;
    expect(await results()).toEqual([false, false, false]);
    expect(showError.mock.calls).toEqual([
      ['name_meeting_speaker does not work'], ['rename_person does not work'], ['Failed to merge the speakers', { description: 'merge_meeting_speakers does not work' }],
    ]);
  });

  test('the people are loaded, and a change gives the new ones', async () => {
    let load = async (): Promise<unknown> => { throw 'The people could not be loaded.'; };
    let hook!: ReturnType<typeof usePeople>;
    const Probe = () => { hook = usePeople(); return null; };
    invoke.mockImplementation(async (command: string) => (command === 'get_people' ? load() : []));
    await act(async () => { create(<Probe />); });
    expect([hook.people, hook.error]).toEqual([null, 'The people could not be loaded.']);
    load = async () => [boris];
    await act(async () => hook.reload());
    expect([hook.people, hook.error]).toEqual([[boris], null]);

    // An older answer that comes late does not bring anybody back
    let answer!: (people: Person[]) => void;
    load = () => new Promise<Person[]>((done) => { answer = done; });
    await act(async () => hook.reload());
    let isDone: boolean | undefined;
    await act(async () => { isDone = await hook.change(PeopleAPI.remove('person-b')); });
    expect(invoke).toHaveBeenLastCalledWith('delete_person', { id: 'person-b' });
    await act(async () => answer([boris]));
    expect([isDone, hook.people]).toEqual([true, []]);

    // What did not work is said, and the list is read again: it was probably an old one
    load = async () => [boris];
    await act(async () => { isDone = await hook.change(Promise.reject('This person is not in the catalogue any more.')); });
    expect([isDone, hook.people, hook.error]).toEqual([false, [boris], null]);
    expect(showError.mock.calls).toEqual([['This person is not in the catalogue any more.']]);
  });

  test('the interface agrees with Rust on who is a person', () => {
    // The tests in person.rs have the same names: a new one belongs there too
    const somebody = [
      'Anna', 'Анна', 'anna', 'Boris', 'Boris\u00a0', '\u202fVera', 'Meg', 'Them all', 'Speaker', 'Speaker2', 'Speaker Anna', 'Speaker 2 Anna',
      'Speaker 2 (Anna)', 'speaker two',
    ];
    const nobody = [
      'You', 'Me', 'Them', 'Others', 'you', 'ME', 'tHEM', 'others', 'Speaker 1', 'Speaker 12', 'speaker 2', 'SPEAKER 3', ' You ', 'You\t', 'you\u202f',
      ' Speaker 2 ', 'Speaker 3\r\n', '', '  ', '\t',
    ];
    expect(somebody.filter((name) => !isPerson(name))).toEqual([]);
    expect(nobody.filter(isPerson)).toEqual([]);
  });
});

test('a line has its time, if there is one', async () => {
  const { transcriptLine } = await import('../../src/lib/speakers');
  const line = (audio_start_time: number | null | undefined, timestamp: string) => ({ id: '1', text: 'Hello', timestamp, audio_start_time, speaker: 'spk_0' }) as any;
  const speakers = [{ key: 'spk_0', name: 'Anna', seconds: 1, person_id: 'person-a' }];
  expect(transcriptLine(line(4512.7, ''), speakers)).toBe('[75:12] Anna: Hello');
  expect(transcriptLine(line(0, ''), speakers)).toBe('[00:00] Anna: Hello');
  expect(transcriptLine(line(undefined, '14:30:05'), speakers)).toBe('14:30:05 Anna: Hello');
  expect(transcriptLine(line(null, ''), speakers)).toBe('Anna: Hello');
});
