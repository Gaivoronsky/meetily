import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originalCore = { ...await import('@tauri-apps/api/core') };
const originalEvent = { ...await import('@tauri-apps/api/event') };
const originalSonner = { ...await import('sonner') };
afterAll(() => {
  mock.module('@tauri-apps/api/core', () => originalCore);
  mock.module('@tauri-apps/api/event', () => originalEvent);
  mock.module('sonner', () => originalSonner);
});

const listeners = new Map<string, (event: { payload: unknown }) => void>();
const invoke = mock(async (command: string, _args?: unknown): Promise<unknown> => (
  command === 'whisper_get_available_models' ? [{ name: 'tiny', status: 'Missing' }, { name: 'base', status: { Downloading: 99 } }] : null
));
mock.module('@tauri-apps/api/core', () => ({ ...originalCore, invoke }));
mock.module('@tauri-apps/api/event', () => ({
  ...originalEvent,
  listen: async (event: string, listener: (event: { payload: unknown }) => void) => {
    listeners.set(event, listener);
    return () => { listeners.delete(event); };
  },
}));
const error = mock((_message: string, _options?: { description?: string; action?: { label: string } }) => {});
mock.module('sonner', () => ({ ...originalSonner, toast: { ...originalSonner.toast, error } }));
const { DownloadProgressToastProvider } = await import('../../src/components/shared/DownloadProgressToast');
const { OllamaDownloadProvider } = await import('../../src/contexts/OllamaDownloadContext');

let view: ReactTestRenderer;
const text = () => {
  const strings = (node: unknown): string => (
    typeof node === 'string' ? node
      : Array.isArray(node) ? node.map(strings).join('')
        : node ? strings((node as { children?: unknown }).children) : ''
  );
  return strings(view.toJSON());
};
const emit = (event: string, payload: unknown) => act(async () => { listeners.get(event)!({ payload }); });
const click = (name: string) => act(async () => {
  view.root.find((node) => node.type === 'button'
    && (node.props['aria-label'] === name || node.props.children === name)).props.onClick();
});

beforeEach(async () => {
  invoke.mockClear();
  await act(async () => { view = create(<DownloadProgressToastProvider />); });
});
afterEach(() => act(() => view.unmount()));

test('downloads of all engines are in one panel', async () => {
  expect(view.toJSON()).toBeNull();
  await emit('parakeet-model-download-progress', {
    modelName: 'parakeet-v3', progress: 43, downloaded_mb: 288.2, total_mb: 670.1, speed_mbps: 12.4, status: 'downloading',
  });
  await emit('model-download-progress', { modelName: 'tiny', progress: 7 });
  await emit('tinyasr-model-download-progress', { modelName: 'en-ru-uk', progress: 9, status: 'downloading' });
  await emit('cohere-model-download-progress', { modelName: 'transcribe-2-nano', progress: 31, status: 'downloading' });
  await emit('builtin-ai-download-progress', { model: 'qwen3.5:4b', progress: 12, downloaded_mb: 313, status: 'downloading' });
  await emit('ollama-model-download-progress', { modelName: 'llama', progress: 5 });
  expect(text()).toContain('43%');
  expect(text()).toContain('288 of 670 MB · 12.4 MB/s');
  expect(text()).toContain('Whisper: tiny');
  expect(text()).toContain('TinyASR: English, Russian, Ukrainian');
  expect(text()).toContain('Cohere: Transcribe 2 Nano');
  // The size comes from the catalog if the backend does not tell it
  expect(text()).toContain('313 of 2614 MiB');
  expect(text()).toContain('Ollama: llama');

  // OllamaDownloadContext shows its own message
  await emit('ollama-model-download-complete', { modelName: 'llama' });
  expect(text()).not.toContain('llama');
});

test('a hidden download comes back only when it ends', async () => {
  const progress = (percent: number) => emit('tinyasr-model-download-progress', {
    modelName: 'ja', progress: percent, status: 'downloading',
  });
  await progress(10);
  await click('Hide');
  await progress(20);
  expect(view.toJSON()).toBeNull();
  await emit('tinyasr-model-download-error', { modelName: 'ja', error: 'connection reset' });
  expect(text()).toContain('Check your internet connection');
});

test('cancelling Whisper asks for the state, because there is no event about it', async () => {
  await emit('model-download-progress', { modelName: 'tiny', progress: 7 });
  await emit('model-download-progress', { modelName: 'base', progress: 99 });
  await click('Cancel the download of tiny');
  expect(invoke.mock.calls[0]).toEqual(['whisper_cancel_download', { modelName: 'tiny' }]);
  expect(text()).toContain('Whisper: tinyCancelled');
  // This one was not cancelled
  expect(text()).toContain('99%');
});

test('a failed summary model is told in a message, because its list is over the panel', async () => {
  await emit('builtin-ai-download-progress', { model: 'gemma3:1b', progress: 5, status: 'downloading' });
  await emit('builtin-ai-download-progress', { model: 'gemma3:1b', progress: 0, status: 'error', error: 'disk full' });
  expect(view.toJSON()).toBeNull();
  expect(error.mock.calls[0]).toMatchObject(['Could not download gemma3:1b', { description: 'The file could not be saved. Is the disk full?' }]);
});

test('a wrong checksum is told as the backend says it', async () => {
  const problem = 'ggml-tiny.bin did not match its published checksum and was deleted. Please try again.';
  await emit('model-download-progress', { modelName: 'tiny', progress: 100 });
  await emit('model-download-error', { modelName: 'tiny', error: problem });
  expect(text()).toContain(problem);
});

test('a summary model is downloaded only after its check, and can be cancelled until then', async () => {
  const progress = (status: string) => emit('builtin-ai-download-progress', { model: 'gemma3:1b', progress: 100, status });
  await progress('downloading');
  expect(text()).not.toContain('Downloaded');
  await click('Cancel the download of gemma3:1b');
  expect(invoke.mock.calls[0]).toEqual(['builtin_ai_cancel_download', { modelName: 'gemma3:1b' }]);
  await progress('cancelled');
  expect(text()).toContain('Cancelled');
  await progress('completed');
  expect(text()).toContain('Downloaded');
});

test('Ollama cannot cancel', async () => {
  await emit('ollama-model-download-progress', { modelName: 'llama', progress: 5 });
  expect(view.root.findAll((node) => node.type === 'button').map(({ props }) => props.children)).toEqual(['Hide']);
});

test('a model that Ollama could not get is told once, and if Ollama is away, what to do', async () => {
  await act(async () => { view.update(<OllamaDownloadProvider>{null}</OllamaDownloadProvider>); });
  const told = async (reason: string) => {
    error.mockClear();
    await emit('ollama-model-download-error', { modelName: 'llama', error: reason });
    return error.mock.calls.map(([title, options]) => [title, options?.description, options?.action?.label]);
  };
  // As src-tauri/src/ollama/ollama.rs says it
  expect(await told('Cannot connect to http://localhost:11434. Check whether Ollama is running.')).toEqual([
    ['Could not reach Ollama', 'Open it, or install it if you do not have it.', 'Download'],
  ]);
  expect(await told('It was not ready after 10 minutes.')).toEqual([['Could not download llama', 'It was not ready after 10 minutes.', undefined]]);
});

test('a refused second request does not end a running download', async () => {
  await emit('parakeet-model-download-progress', { modelName: 'v3', progress: 43, status: 'downloading' });
  await emit('parakeet-model-download-error', { modelName: 'v3', error: 'Download already in progress for model: v3' });
  await emit('tinyasr-model-download-progress', { modelName: 'ja', progress: 9, status: 'downloading' });
  await emit('tinyasr-model-download-error', { modelName: 'ja', error: 'This model is already downloading' });
  expect(text()).toContain('43%');
  expect(text()).toContain('9%');
  expect(text()).not.toContain('already');
});
