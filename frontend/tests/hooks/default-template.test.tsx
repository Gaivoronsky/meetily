import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create } from 'react-test-renderer';

const modules = ['@tauri-apps/api/core', '../../src/contexts/RecordingWindowContext'];
const originals = await Promise.all(modules.map(async (name) => ({ ...await import(name) })));
afterAll(() => { modules.forEach((name, index) => mock.module(name, () => originals[index])); });

const TEMPLATES = ['standard_meeting', 'daily_standup', 'retrospective'].map((id) => ({ id, name: id, description: '' }));
let list: () => Promise<typeof TEMPLATES>;
let context: { settings: { template: string } | null; error: string | null };
mock.module('@tauri-apps/api/core', () => ({ ...originals[0], invoke: async () => list() }));
mock.module('../../src/contexts/RecordingWindowContext', () => ({ ...originals[1], useRecordingWindow: () => context }));
const { useTemplates } = await import('../../src/hooks/meeting-details/useTemplates');
const { tellTemplatesChanged } = await import('../../src/hooks/useTemplateList');

const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
let templates: ReturnType<typeof useTemplates>;
let preferred: string | null;
function Meeting() {
  templates = useTemplates(preferred);
  return null;
}
const open = async () => {
  let view!: ReturnType<typeof create>;
  await act(async () => { view = create(<Meeting />); });
  return () => act(async () => { view.update(<Meeting />); });
};
beforeEach(() => {
  list = async () => TEMPLATES;
  context = { settings: { template: 'daily_standup' }, error: null };
  preferred = null;
  Object.defineProperty(globalThis, 'window', { configurable: true, value: new EventTarget() });
});
afterEach(() => {
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow);
  else Reflect.deleteProperty(globalThis, 'window');
});

test('a meeting starts with the default template, and its own choice stays there', async () => {
  const update = await open();
  expect(templates).toMatchObject({ selectedTemplate: 'daily_standup', isLoading: false });
  await act(async () => { templates.handleTemplateSelection('retrospective', 'Retrospective'); });
  context = { settings: { template: 'standard_meeting' }, error: null };
  await update();
  expect(templates.selectedTemplate).toBe('retrospective');
  await open();
  expect(templates.selectedTemplate).toBe('standard_meeting');
});

test('an automatic summary has to wait for both the settings and the templates', async () => {
  let answer = (_templates: typeof TEMPLATES) => {};
  list = () => new Promise((resolve) => { answer = resolve; });
  const update = await open();
  expect(templates.isLoading).toBe(true);
  context = { settings: null, error: null };
  await act(async () => { answer(TEMPLATES); });
  expect(templates.isLoading).toBe(true);
  context = { settings: { template: 'retrospective' }, error: null };
  await update();
  expect(templates).toMatchObject({ selectedTemplate: 'retrospective', isLoading: false });
});

test('a deleted template, or settings that cannot be loaded, mean the standard one', async () => {
  context = { settings: { template: 'my_template' }, error: null };
  const update = await open();
  expect(templates).toMatchObject({ selectedTemplate: 'standard_meeting', isLoading: false });
  context = { settings: null, error: 'Store is unavailable' };
  await update();
  expect(templates).toMatchObject({ selectedTemplate: 'standard_meeting', isLoading: false });
  list = async () => { throw 'Not found'; };
  await open();
  expect(templates).toMatchObject({ selectedTemplate: 'standard_meeting', isLoading: false, availableTemplates: [] });
});

test('a continued meeting keeps the template of its summary, unless that is gone or another one is chosen', async () => {
  preferred = 'retrospective';
  await open();
  expect(templates.selectedTemplate).toBe('retrospective');
  await act(async () => { templates.handleTemplateSelection('standard_meeting', 'Standard'); });
  expect(templates.selectedTemplate).toBe('standard_meeting');
  preferred = 'deleted';
  await open();
  expect(templates.selectedTemplate).toBe('daily_standup');
});

test('whoever has chosen the template for tasks gets the standard one, unless it is a file of their own', async () => {
  preferred = 'action_items';
  await open();
  expect(templates.selectedTemplate).toBe('standard_meeting');
  preferred = null;
  context = { settings: { template: 'action_items' }, error: null };
  await open();
  expect(templates.selectedTemplate).toBe('standard_meeting');
  list = async () => [...TEMPLATES, { id: 'action_items', name: 'Our tasks', description: '' }];
  await open();
  expect(templates.selectedTemplate).toBe('action_items');
});

test('a template that was written or deleted in the settings changes the open meeting', async () => {
  await open();
  await act(async () => { templates.handleTemplateSelection('retrospective', 'Retrospective'); });
  list = async () => [...TEMPLATES.slice(0, 2), { id: 'mail', name: 'Mail', description: '' }];
  await act(async () => { tellTemplatesChanged(); });
  expect(templates.availableTemplates.map(({ id }) => id)).toEqual(['standard_meeting', 'daily_standup', 'mail']);
  expect(templates.selectedTemplate).toBe('daily_standup');
});
