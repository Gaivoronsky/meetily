import React from 'react';
import { afterAll, beforeEach, describe, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originalCore = { ...await import('@tauri-apps/api/core') };
afterAll(() => { mock.module('@tauri-apps/api/core', () => originalCore); });

const invoke = mock(async (_command: string, _args?: unknown): Promise<unknown> => []);
mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));

const { LIVE_SPEAKERS, liveSpeakers, speakerColor, speakerName, speakersOf, textWithSpeaker, withLiveSpeaker } = await import('../../src/lib/speakers');
const { SpeakerEditor } = await import('../../src/components/MeetingDetails/SpeakerBar');
const { useMeetingSpeakers } = await import('../../src/hooks/useMeetingSpeakers');

const anna = { key: 'spk_0', name: 'Anna', seconds: 90 };
const second = { key: 'spk_1', name: null, seconds: 30 };

beforeEach(() => {
  invoke.mockReset();
  invoke.mockImplementation(async () => []);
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

describe('editing speakers', () => {
  test('saves a name and merges with another speaker', async () => {
    const onRename = mock(async (_name: string) => {});
    const onMerge = mock(async (_key: string) => {});
    let view!: ReactTestRenderer;
    act(() => {
      view = create(
        <SpeakerEditor speaker={second} speakers={[anna, second]} attendees={[]} onRename={onRename} onMerge={onMerge} />
      );
    });
    act(() => view.root.findByType('input').props.onChange({ target: { value: 'Boris' } }));
    await act(async () => view.root.findByType('form').props.onSubmit({ preventDefault() {} }));
    expect(onRename).toHaveBeenCalledWith('Boris');

    const mergeButtons = view.root.findAllByType('button').filter(({ props }) => props.type === 'button');
    expect(mergeButtons.map(({ props }) => props.children)).toEqual(['Anna']);
    await act(async () => mergeButtons[0].props.onClick());
    expect(onMerge).toHaveBeenCalledWith('spk_0');
  });

  test('offers the invited people, but sets no name by itself', async () => {
    const onRename = mock(async (_name: string) => {});
    let view!: ReactTestRenderer;
    act(() => {
      view = create(
        <SpeakerEditor speaker={second} speakers={[anna, second]} attendees={['Anna', 'Boris', 'Vera']} onRename={onRename} onMerge={async () => {}} />
      );
    });
    const offered = () => view.root.findAllByType('button').map(({ props }) => props.title).filter(Boolean);
    // Anna has spoken as somebody else
    expect(offered()).toEqual(['Boris', 'Vera']);
    expect(view.root.findByType('input').props.value).toBe('');
    expect(onRename).not.toHaveBeenCalled();
    act(() => view.root.findByType('input').props.onChange({ target: { value: 've' } }));
    expect(offered()).toEqual(['Vera']);
    await act(async () => view.root.findAllByProps({ title: 'Vera' })[0].props.onClick());
    expect(onRename.mock.calls).toEqual([['Vera']]);
  });

  test('reloads the transcript after a merge, not after a rename', async () => {
    const onTranscriptsChanged = mock(async () => {});
    const transcripts: unknown[] = [];
    let hook!: ReturnType<typeof useMeetingSpeakers>;
    const Probe = () => {
      hook = useMeetingSpeakers('m', transcripts, onTranscriptsChanged);
      return null;
    };
    invoke.mockImplementation(async (command: string) => (
      command === 'get_meeting_speakers' ? [anna, second]
        : command === 'rename_meeting_speaker' ? [anna, { ...second, name: 'Boris' }]
          : [anna]
    ));
    await act(async () => { create(<Probe />); });
    expect(hook.speakers).toEqual([anna, second]);

    await act(async () => { await hook.rename('spk_1', 'Boris'); });
    expect(hook.speakers[1].name).toBe('Boris');
    expect(onTranscriptsChanged).not.toHaveBeenCalled();

    await act(async () => { await hook.merge('spk_1', 'spk_0'); });
    expect(invoke).toHaveBeenLastCalledWith('merge_meeting_speakers', {
      meetingId: 'm', fromKey: 'spk_1', intoKey: 'spk_0',
    });
    expect(hook.speakers).toEqual([anna]);
    expect(onTranscriptsChanged).toHaveBeenCalledTimes(1);
  });
});

test('a line has its time, if there is one', async () => {
  const { transcriptLine } = await import('../../src/lib/speakers');
  const line = (audio_start_time: number | null | undefined, timestamp: string) => ({ id: '1', text: 'Hello', timestamp, audio_start_time, speaker: 'spk_0' }) as any;
  const speakers = [{ key: 'spk_0', name: 'Anna', seconds: 1 }];
  expect(transcriptLine(line(4512.7, ''), speakers)).toBe('[75:12] Anna: Hello');
  expect(transcriptLine(line(0, ''), speakers)).toBe('[00:00] Anna: Hello');
  expect(transcriptLine(line(undefined, '14:30:05'), speakers)).toBe('14:30:05 Anna: Hello');
  expect(transcriptLine(line(null, ''), speakers)).toBe('Anna: Hello');
});
