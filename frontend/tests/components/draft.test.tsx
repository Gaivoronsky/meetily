import React from 'react';
import { beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { useDraft } from '../../src/hooks/useDraft';

let works = true;
const save = mock(async (_text: string) => works);
let draft: ReturnType<typeof useDraft>;
function Field({ value }: { value: string }) {
  draft = useDraft(value, save, { clean: (text) => text.trim(), delay: 20 });
  return null;
}

beforeEach(() => { works = true; save.mockClear(); });
const pause = () => act(async () => { await new Promise((done) => setTimeout(done, 40)); });

test('a text is saved once after a pause, and at once when the page goes', async () => {
  let view!: ReactTestRenderer;
  await act(async () => { view = create(<Field value="old" />); });
  await act(async () => { draft.change('n'); });
  await act(async () => { draft.change('new'); });
  // Something else reloads the stored value meanwhile
  await act(async () => { view.update(<Field value="old, loaded again" />); });
  expect(draft.text).toBe('new');
  await act(async () => { await new Promise((done) => setTimeout(done, 40)); });
  expect(save.mock.calls).toEqual([['new']]);
  await act(async () => { draft.change('last'); });
  await act(async () => { view.unmount(); });
  expect(save.mock.calls).toEqual([['new'], ['last']]);
});

test('a space before the next word stays when the saved text comes back', async () => {
  let view!: ReactTestRenderer;
  await act(async () => { view = create(<Field value="Mail" />); });
  await act(async () => { draft.change('Work '); });
  await pause();
  await act(async () => { view.update(<Field value="Work" />); });
  expect(draft.text).toBe('Work ');
  await act(async () => { draft.leave(); });
  expect(draft.text).toBe('Work');
  // Somebody else changes it
  await act(async () => { view.update(<Field value="Other" />); });
  expect(draft.text).toBe('Other');
  await act(async () => { view.unmount(); });
});

test('a text that could not be saved stays and is saved later', async () => {
  let view!: ReactTestRenderer;
  await act(async () => { view = create(<Field value="old" />); });
  works = false;
  await act(async () => { draft.change('typed'); });
  await act(async () => { view.update(<Field value="typed" />); });
  await pause();
  await act(async () => { view.update(<Field value="old" />); });
  expect(draft.text).toBe('typed');
  works = true;
  await act(async () => { view.unmount(); });
  expect(save.mock.calls.at(-1)).toEqual(['typed']);
  expect(save).toHaveBeenCalledTimes(2);
});
