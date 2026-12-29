import React from 'react';
import { afterAll, afterEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const core = { ...await import('@tauri-apps/api/core') };
afterAll(() => { mock.module('@tauri-apps/api/core', () => core); });

const downloaded = { status: 'Available', size_mb: 1 };
const answers: Record<string, unknown> = {
  get_voice_models: { models: [{ id: 'deepgram/nova-3', company: 'Deepgram', name: 'Nova-3' }], with_key: [] },
  whisper_get_available_models: [{ name: 'small', ...downloaded }, { name: 'large-v3', size_mb: 1, status: 'Missing' }],
  parakeet_get_available_models: [{ name: 'parakeet-tdt-0.6b-v3-int8', ...downloaded }],
  tinyasr_get_available_models: [{ name: 'en-ru-uk', title: 'English, Russian, Ukrainian', languages: ['en'], ...downloaded }],
};
mock.module('@tauri-apps/api/core', () => ({ ...core, invoke: async (command: string) => answers[command] }));
const { VoiceModelRows } = await import('../../src/components/Dictation/VoiceModel');
const { Select, SelectContent, SelectItem } = await import('../../src/components/ui/select');

let view: ReactTestRenderer;
let chosen: string | null | undefined;
const show = (value: string | null) => act(async () => { view = create(<VoiceModelRows value={value} onChange={(model) => { chosen = model; }} />); });
afterEach(async () => {
  await act(async () => { view.unmount(); });
  chosen = undefined;
});

/** The closed list is not drawn, so its choices are read from what it was given */
function choices(node: React.ReactNode): string[] {
  return React.Children.toArray(node).flatMap((child) => {
    if (!React.isValidElement<{ value?: string; children?: React.ReactNode }>(child)) return [];
    return child.type === SelectItem ? [child.props.value!] : choices(child.props.children);
  });
}
const offered = () => choices(view.root.findByType(SelectContent).props.children);
const text = () => JSON.stringify(view.toJSON());

test('the downloaded models of this Mac are offered besides the companies', async () => {
  await show(null);
  expect(offered()).toEqual(['local', 'localWhisper/small', 'parakeet/parakeet-tdt-0.6b-v3-int8', 'tinyasr/en-ru-uk', 'deepgram/nova-3']);
  expect(text()).toContain('The one of Settings > Transcription. The sound stays on this Mac.');
  await act(async () => { view.root.findByType(Select).props.onValueChange('localWhisper/small'); });
  expect(chosen).toBe('localWhisper/small');
  await act(async () => { view.root.findByType(Select).props.onValueChange('local'); });
  expect(chosen).toBeNull();
});

test('an own model on this Mac needs no key, and says when it is gone', async () => {
  await show('localWhisper/small');
  expect(text()).toContain('Only for this mode. The sound stays on this Mac.');
  expect(text()).not.toContain('Key for');
  await act(async () => { view.unmount(); });
  await show('localWhisper/large-v3');
  expect(text()).toContain('It is not downloaded, so the model of Settings > Transcription writes the text.');
  expect(offered()).toContain('localWhisper/large-v3');
  await act(async () => { view.unmount(); });
  await show('deepgram/nova-3');
  expect(text()).toContain('Key for Deepgram');
});
