import React from 'react';
import { afterAll, afterEach, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const paths = [
  '@tauri-apps/api/core', 'sonner', '../../src/components/ui/dialog', '../../src/components/ui/dropdown-menu', '../../src/contexts/RecordingWindowContext',
];
const originals = await Promise.all(paths.map(async (path) => [path, { ...await import(path) }] as const));
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });

const STANDARD = { name: 'Standard', description: 'For all', sections: [{ title: 'Summary', instruction: 'In short', format: 'paragraph' }] };
let stored: Record<string, { template: any; is_own: boolean; is_built_in: boolean }>;
let failure: string | null;
const invoke = mock(async (command: string, args: any): Promise<unknown> => {
  if (command === 'api_list_templates') {
    return Object.entries(stored).map(([id, { template, ...rest }]) => ({ id, name: template.name, description: template.description, ...rest }));
  }
  if (failure) throw failure;
  if (command === 'get_summary_template') return structuredClone(stored[args.id].template);
  if (command === 'save_summary_template') {
    const id = args.id ?? 'new';
    stored[id] = { template: args.template, is_own: true, is_built_in: stored[id]?.is_built_in ?? false };
    return id;
  }
  if (command === 'delete_summary_template') {
    if (stored[args.id].is_built_in) stored[args.id] = { template: STANDARD, is_own: false, is_built_in: true };
    else delete stored[args.id];
  }
  return null;
});
mock.module('@tauri-apps/api/core', () => ({ ...originals[0][1], invoke }));
const toast = { error: mock((_text: string, _more?: unknown) => {}) };
mock.module('sonner', () => ({ toast }));
const Box = ({ children }: any) => <div>{children}</div>;
mock.module('../../src/components/ui/dialog', () => ({
  ...originals[2][1],
  Dialog: ({ open, onOpenChange, children }: any) => (open ? <section data-close={() => onOpenChange(false)}>{children}</section> : null),
  DialogContent: Box, DialogDescription: Box, DialogFooter: Box, DialogHeader: Box, DialogTitle: Box,
}));
mock.module('../../src/components/ui/dropdown-menu', () => ({
  ...originals[3][1], DropdownMenu: Box, DropdownMenuTrigger: Box, DropdownMenuContent: Box,
  DropdownMenuItem: ({ children, onClick }: any) => <button role="menuitem" onClick={onClick}>{children}</button>,
}));
const change = mock(async (_choice: unknown) => {});
mock.module('../../src/contexts/RecordingWindowContext', () => ({ ...originals[4][1], useRecordingWindow: () => ({ settings: { template: 'mail' }, change }) }));
const { SummaryTemplates } = await import('../../src/components/SummaryTemplates');

const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
let view: ReactTestRenderer;
const words = (node: any): string => (typeof node === 'string' ? node : (node.children ?? []).map(words).join(''));
const buttons = (label: string) => view.root.findAllByType('button').filter((button) => (button.props['aria-label'] ?? words(button).trim()) === label);
const press = (label: string, index = 0) => act(async () => { buttons(label)[index].props.onClick(); });
const dialogs = () => view.root.findAllByType('section').filter(({ props }) => props['data-close']);
const input = (match: (props: any) => boolean) => view.root.findAll(({ type, props }) => (type === 'input' || type === 'textarea') && match(props))[0].props;
const write = (match: (props: any) => boolean, value: string) => act(async () => { input(match).onChange({ target: { value } }); });
const isName = ({ maxLength }: any) => maxLength === 60;
const isInstruction = ({ rows }: any) => rows === 5;
const labelled = (label: string) => (props: any) => props['aria-label'] === label;
beforeEach(async () => {
  stored = {
    standard_meeting: { template: STANDARD, is_own: false, is_built_in: true },
    mail: { template: { name: 'Mail', description: '', instruction: 'Write a letter', sections: [] }, is_own: true, is_built_in: false },
  };
  failure = null;
  for (const spy of [invoke, change, toast.error]) spy.mockClear();
  Object.defineProperty(globalThis, 'window', { configurable: true, value: new EventTarget() });
  await act(async () => { view = create(<SummaryTemplates />); });
});
afterEach(async () => {
  await act(async () => view.unmount());
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow);
  else Reflect.deleteProperty(globalThis, 'window');
});

test('a new template is written with an instruction and a table', async () => {
  await press('New template');
  expect(buttons('Save')[0].props.disabled).toBe(true);
  await write(isName, 'Client letter');
  await write(isInstruction, 'Write to the client');
  expect(buttons('Save')[0].props.disabled).toBe(false);
  await press('Add section');
  expect(buttons('Save')[0].props.disabled).toBe(true);
  await write(labelled('Heading of section 1'), 'Tasks');
  await write(labelled('Instruction for section 1'), 'Who does what');
  await act(async () => { view.root.findAll(({ props }) => props.value === 'paragraph' && !!props.onValueChange)[0].props.onValueChange('table'); });
  await write(labelled('Columns of section 1'), 'Owner, Task');
  await press('Save');
  expect(stored.new.template).toEqual({
    name: 'Client letter', description: '', instruction: 'Write to the client', keep_empty_sections: false,
    sections: [{ title: 'Tasks', instruction: 'Who does what', format: 'list', item_format: '| **Owner** | **Task** |\n| --- | --- |' }],
  });
  expect(dialogs()).toHaveLength(0);
  expect(words(view.root)).toContain('Client letter');
});

test('a changed built-in template keeps its place and can be restored', async () => {
  await press('Edit Standard');
  await write(isName, 'Our standard');
  await press('Save');
  expect([stored.standard_meeting.template.name, stored.standard_meeting.is_own]).toEqual(['Our standard', true]);
  expect(words(view.root)).toContain('Changed');
  await press('Restore the original');
  expect(words(view.root)).toContain('Your changes to “Our standard” are deleted.');
  await press('Restore');
  expect(stored.standard_meeting.template.name).toBe('Standard');
  expect(change).not.toHaveBeenCalled();
});

test('a copy is a new template, and nothing is stored before it is saved', async () => {
  await press('Duplicate', 1);
  expect(input(isName).value).toBe('Mail copy');
  // Nothing was changed, so nothing is asked
  await press('Cancel');
  expect(dialogs()).toHaveLength(0);
  expect(Object.keys(stored)).toEqual(['standard_meeting', 'mail']);
});

test('changes are not lost by accident', async () => {
  await press('Edit Mail');
  await write(isInstruction, 'Write two letters');
  await act(async () => { dialogs()[0].props['data-close'](); });
  expect(dialogs()).toHaveLength(2);
  await press('Cancel', 1);
  expect(input(isInstruction).value).toBe('Write two letters');
  failure = 'The disk is full';
  await press('Save');
  expect(toast.error.mock.calls[0][0]).toBe('Could not save the template');
  expect(input(isInstruction).value).toBe('Write two letters');
  await press('Cancel');
  await press('Discard');
  expect(dialogs()).toHaveLength(0);
  expect(stored.mail.template.instruction).toBe('Write a letter');
});

test('deleting the default template makes the standard one the default', async () => {
  await press('Delete');
  await press('Delete', buttons('Delete').length - 1);
  expect(Object.keys(stored)).toEqual(['standard_meeting']);
  expect(change.mock.calls).toEqual([[{ template: 'standard_meeting' }]]);
  expect(words(view.root)).not.toContain('Mail');
});

test('sections can be moved and removed', async () => {
  await press('Edit Standard');
  await press('Add section');
  await write(labelled('Heading of section 2'), 'Risks');
  await write(labelled('Instruction for section 2'), 'What can go wrong');
  await press('Move section 2 up');
  expect(input(labelled('Heading of section 1')).value).toBe('Risks');
  await press('Remove section 2');
  await press('Save');
  expect(stored.standard_meeting.template.sections.map(({ title }: any) => title)).toEqual(['Risks']);
});
