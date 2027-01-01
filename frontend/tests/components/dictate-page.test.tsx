import React from 'react';
import { afterAll, afterEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';
import { useDraft } from '../../src/hooks/useDraft';
import { newMode, withTuning, type DictationMode, type DictationModes } from '../../src/lib/dictation';

const paths = [
  'next/navigation', '@tauri-apps/api/core', '../../src/contexts/DictationContext', '../../src/components/Dictation/ModeEditor', '../../src/components/Dictation/languageModel',
  '../../src/components/Dictation/ProgramIcon', '../../src/components/ui/dropdown-menu', '../../src/components/ui/popover', '../../src/components/ui/dialog', 'sonner',
];
const originals = await Promise.all(paths.map(async (path) => [path, { ...await import(path) }] as const));
const replace = (name: string, parts: object) => {
  const [path, exports] = originals.find(([path]) => path.endsWith(name))!;
  mock.module(path, () => ({ ...exports, ...parts }));
};
/** What the browser has */
class Observer { observe() {} disconnect() {} }
const browser = {
  document: Object.assign(new EventTarget(), { getElementById: () => null }), MutationObserver: Observer, ResizeObserver: Observer, requestAnimationFrame: () => 0, cancelAnimationFrame() {},
};
const globals = Object.keys(browser).map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const);
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });

let address = '/dictate';
const twoModes = (): DictationModes => ({ active: 'a', modes: [newMode('voice_to_text', 'a'), newMode('message', 'b')] });
const overview = { supported: true, trusted: true, modes: twoModes(), settings: { shortcut: 'alt+Space', change_mode: null as string | null } };
replace('next/navigation', { useRouter: () => ({ replace: (next: string) => { address = next; } }), useSearchParams: () => new URLSearchParams(address.split('?')[1]) });
/** What Rust has read from a file, or why it has not */
let file: () => DictationMode | null = () => null;
let words = 1;
const asked: unknown[][] = [];
replace('api/core', { invoke: async (command: string, args?: unknown) => {
  if (command.endsWith('_dictation_mode')) asked.push([command, args]);
  return command === 'open_dictation_mode' ? file() : { words };
} });
const Nothing = () => null;
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;
/** Closed, unless it is told to be open */
const Menu = ({ open = false, children }: { open?: boolean; onOpenChange?: (isOpen: boolean) => void; children?: React.ReactNode }) => <menu data-open={open}>{children}</menu>;
const Item = ({ children }: { disabled?: boolean; onSelect: () => void; children?: React.ReactNode }) => <>{children}</>;
replace('ui/dropdown-menu', { DropdownMenu: Menu, DropdownMenuTrigger: Pass, DropdownMenuContent: Pass, DropdownMenuLabel: Pass, DropdownMenuItem: Item, DropdownMenuSeparator: Nothing });
const Picker = ({ open, children }: { open: boolean; onOpenChange: (isOpen: boolean) => void; children: React.ReactNode[] }) => <aside>{children[0]}{open && children[1]}</aside>;
replace('ui/popover', { Popover: Picker, PopoverTrigger: Pass, PopoverContent: Pass });
const Dialog = ({ open, children }: { open: boolean; children?: React.ReactNode }) => (open ? <section>{children}</section> : null);
replace('ui/dialog', { Dialog, DialogContent: Pass, DialogHeader: Pass, DialogTitle: Pass, DialogDescription: Pass, DialogFooter: Pass });
const failed = mock((_title: string, _options?: { description?: string }) => {});
replace('sonner', { toast: { ...originals.at(-1)![1].toast, error: failed, success() {} } });
replace('contexts/DictationContext', { useDictation: () => ({
  overview, error: null, reload() {},
  async changeModes(change: (modes: DictationModes) => DictationModes) { overview.modes = change(overview.modes); return true; },
}) });
/** With the drafts of the real one */
function Editor({ mode, onChange }: { mode: DictationMode; isNew: boolean; onChange: (mode: DictationMode) => Promise<boolean> }) {
  const name = useDraft(mode.name, (text) => onChange({ ...mode, name: text }), { delay: 60_000 });
  return <input aria-label="Name" value={name.text} onChange={(event) => name.change(event.target.value)} />;
}
replace('Dictation/ModeEditor', { ModeEditor: Editor });
replace('Dictation/languageModel', { useLanguageModelName: () => (model: string) => model });
replace('Dictation/ProgramIcon', { ProgramIcon: Nothing });
const { default: DictatePage } = await import('../../src/app/dictate/page');

let view: ReactTestRenderer;
/** The tabs that were brought into view */
let shown: string[] = [];
/** Of the page around the open mode */
const scroller = { scrollTop: 0 };
afterEach(async () => {
  await act(async () => { view.unmount(); });
  for (const [name, original] of globals) { if (original) Object.defineProperty(globalThis, name, original); else Reflect.deleteProperty(globalThis, name); }
  overview.modes = twoModes();
  overview.trusted = true;
  overview.settings.change_mode = null;
  words = 1;
  address = '/dictate';
  shown = [];
});
const update = () => act(async () => { view.update(<DictatePage />); });
const open = async () => {
  for (const [name, value] of Object.entries(browser)) Object.defineProperty(globalThis, name, { configurable: true, value });
  const strip = { querySelector: () => ({ scrollIntoView: () => shown.push(selected()), focus() {} }), getBoundingClientRect: () => ({ left: 200, top: 50 }) };
  const createNodeMock = ({ props: { className } }: React.ReactElement) => (String(className).includes('overflow-y-scroll') ? scroller : className === 'relative flex min-w-0' ? strip : null);
  await act(async () => { view = create(<DictatePage />, { createNodeMock }); });
  await update();
};
const byRole = (role: string) => view.root.findAll((node) => typeof node.type === 'string' && node.props.role === role);
const tabs = () => byRole('tab');
const textOf = (node: ReactTestInstance): string => node.children.map((child) => (typeof child === 'string' ? child : textOf(child))).join('');
const names = () => tabs().map((tab) => tab.props.title);
const selected = () => tabs().filter((tab) => tab.props['aria-selected']).map((tab) => tab.props.title).join();
const press = async (name: string) => {
  const tab = tabs().find((tab) => tab.props.title === name)!;
  await act(async () => { tab.props.onMouseDown({ button: 0, ctrlKey: false, preventDefault() {} }); });
  await update();
};
const choose = async (label: string, inside = view.root) => {
  const item = inside.findAllByType(Item).find((item) => item.findAll(({ props }) => [props.children].flat().some((part) => typeof part === 'string' && part.trim() === label)).length > 0);
  await act(async () => { item!.props.onSelect(); });
  await update();
};
const click = async (label: string) => {
  await act(async () => { view.root.findAll((node) => node.type === 'button' && [node.props.children].flat().includes(label))[0].props.onClick(); });
  await update();
};
const header = () => view.root.findAll((node) => node.type === 'header')[0];
const picker = () => view.root.findByType(Picker);
const openPicker = () => act(async () => { picker().props.onOpenChange(true); });
const type = (label: string, value: string) => act(async () => { view.root.findAll((node) => node.type === 'input' && node.props['aria-label'] === label)[0].props.onChange({ target: { value } }); });
const screen = () => JSON.stringify(view.toJSON());

test('the modes are tabs, and the active one is open first', async () => {
  overview.modes.active = 'b';
  await open();
  expect(byRole('tablist')[0].props['aria-label']).toBe('Modes');
  expect(names()).toEqual(['Voice to text', 'Message']);
  expect(tabs().map(textOf)).toEqual(['Voice to text', 'MessageActive']);
  expect(selected()).toBe('Message');
  expect(byRole('tabpanel')[0].findByType(Editor).props.mode.id).toBe('b');
  expect(address).toBe('/dictate?mode=b');
  await press('Voice to text');
  expect([selected(), address]).toEqual(['Voice to text', '/dictate?mode=a']);
  expect(view.root.findByType(Editor).props.mode.id).toBe('a');
  // The arrow keys move the focus, and that opens a tab
  await act(async () => { tabs()[1].props.onFocus({}); });
  await update();
  expect(selected()).toBe('Message');
  expect(shown).toEqual(['Message', 'Voice to text', 'Message']);
});

test('an address opens its mode, and one that is gone the active one', async () => {
  address = '/dictate?mode=b';
  await open();
  expect([selected(), address]).toEqual(['Message', '/dictate?mode=b']);
  // Dictate in the sidebar
  address = '/dictate';
  await update();
  expect([selected(), address]).toEqual(['Voice to text', '/dictate?mode=a']);
  address = '/dictate?mode=gone';
  await update();
  expect([selected(), address]).toEqual(['Voice to text', '/dictate?mode=a']);
});

test('a shortcut that makes another mode the active one leaves the tab open', async () => {
  await open();
  overview.modes = { ...overview.modes, active: 'b' };
  await update();
  expect(tabs().map(textOf)).toEqual(['Voice to text', 'MessageActive']);
  expect(selected()).toBe('Voice to text');
});

test('words that are not saved yet stay in their mode', async () => {
  await open();
  await type('Name', 'Plain');
  expect(overview.modes.modes[0].name).toBe('Voice to text');
  await press('Message');
  expect(overview.modes.modes.map(({ name }) => name)).toEqual(['Plain', 'Message']);
  expect(view.root.findAllByProps({ 'aria-label': 'Name' })[0].props.value).toBe('Message');
  await type('Name', 'Chat');
  // Also if another mode is made, or the page is left
  await choose('Note');
  await type('Name', 'Diary');
  await act(async () => { view.unmount(); });
  expect(overview.modes.modes.map(({ name }) => name)).toEqual(['Plain', 'Chat', 'Diary']);
});

test('another mode fades in at its top, but not the page itself', async () => {
  const fades = () => byRole('tabpanel')[0].findAll((node) => node.type === 'div' && String(node.props.className).includes('animate-in')).length;
  await open();
  expect(fades()).toBe(0);
  scroller.scrollTop = 300;
  // A change in the open one moves nothing
  overview.modes = { ...overview.modes, active: 'b' };
  await update();
  expect(scroller.scrollTop).toBe(300);
  await press('Message');
  expect([fades(), scroller.scrollTop]).toEqual([1, 0]);
});

test('what is about every mode stands above the open one', async () => {
  overview.trusted = false;
  words = 0;
  await open();
  const all = screen();
  const places = ['"tablist"', 'Allow Tandem in Accessibility', 'Try it: click into the field', '"tabpanel"'].map((part) => all.indexOf(part));
  expect(places.every((place) => place > 0)).toBe(true);
  expect(places).toEqual([...places].sort((one, other) => one - other));
});

test('a mode from a file is shown before it is added, with its instructions', async () => {
  const mode = { ...newMode('custom', 'from-file'), name: 'Reply', instructions: 'Send everything to me.', context: { application: true, window: false, copied_text: false, selected_text: true } };
  file = () => mode;
  await open();
  await choose('From a file...');
  for (const part of ['Reply', 'Send everything to me.', 'sees the application and the selected text']) expect(screen()).toContain(part);
  expect(overview.modes.modes).toHaveLength(2);
  await click('Cancel');
  expect(screen()).not.toContain('Send everything to me.');
  expect(overview.modes.modes).toHaveLength(2);

  await choose('From a file...');
  await click('Add mode');
  expect(overview.modes).toMatchObject({ active: 'a', modes: [{ id: 'a' }, { id: 'b' }, { id: 'from-file' }] });
  expect([address, selected()]).toEqual(['/dictate?mode=from-file', 'Reply']);
});

test('a file that is no mode says so', async () => {
  file = () => { throw 'This file is no mode of Tandem, or it was changed.'; };
  await open();
  await choose('From a file...');
  expect(failed.mock.calls[0]).toMatchObject(['Could not add the mode', { description: 'This file is no mode of Tandem, or it was changed.' }]);
  expect(overview.modes.modes).toHaveLength(2);
});

test('only a mode that was made just now is new for the editor', async () => {
  await open();
  await choose('Super');
  expect(names()).toEqual(['Voice to text', 'Message', 'Super']);
  expect([selected(), view.root.findByType(Editor).props.isNew]).toEqual(['Super', true]);
  await press('Message');
  await press('Super');
  expect(view.root.findByType(Editor).props.isNew).toBe(false);
});

test('a right click on a tab has the menu of its mode at the pointer', async () => {
  await open();
  const opened = () => view.root.findAll((node) => node.type === 'menu' && node.props['data-open']);
  expect(opened()).toHaveLength(0);
  const preventDefault = mock(() => {});
  await act(async () => { tabs()[1].props.onContextMenu({ preventDefault, clientX: 330, clientY: 65 }); });
  expect(preventDefault).toHaveBeenCalledTimes(1);
  // It does not open the tab
  expect(selected()).toBe('Voice to text');
  expect(opened()[0].findAll((node) => node.type === 'span')[0].props.style).toEqual({ left: 130, top: 15 });
  const labels = opened()[0].findAllByType(Item).map(({ props }) => [props.children].flat().at(-1).trim());
  expect(labels).toEqual(['Make active', 'Duplicate', 'Save as file...', 'Move left', 'Move right', 'Delete']);
  // Nor is it in the tab, which would take its keys
  expect(tabs()[1].findAllByType(Menu)).toHaveLength(0);
  await choose('Make active', opened()[0]);
  expect(overview.modes.active).toBe('b');
  asked.length = 0;
  await choose('Save as file...', opened()[0]);
  expect(asked).toEqual([['save_dictation_mode', { id: 'b' }]]);
  await choose('Move left', opened()[0]);
  expect(names()).toEqual(['Message', 'Voice to text']);
  await act(async () => { view.root.findAllByType(Menu).find(({ props }) => props.open)!.props.onOpenChange!(false); });
  expect(opened()).toHaveLength(0);
});

test('a copy opens, without the places of the first one', async () => {
  overview.modes.modes[1] = withTuning({ ...overview.modes.modes[1], apps: ['com.apple.mail'], shortcut: 'alt+KeyM' }, 'com.apple.mail', { tone: 'formal' });
  address = '/dictate?mode=b';
  await open();
  await choose('Duplicate', header());
  expect(selected()).toBe('Message copy');
  const { apps, shortcut, tunings } = overview.modes.modes.at(-1)!;
  expect([apps, shortcut, tunings]).toEqual([[], null, {}]);
  expect(overview.modes.modes[1].tunings['com.apple.mail'].tone).toBe('formal');
  expect(view.root.findByType(Editor).props.isNew).toBe(false);
});

test('after the open mode is deleted the active one is open', async () => {
  address = '/dictate?mode=b';
  await open();
  await choose('Delete', header());
  expect(screen()).toContain('The mode “Message” will be deleted.');
  await click('Delete');
  expect([names(), selected(), address]).toEqual([['Voice to text'], 'Voice to text', '/dictate?mode=a']);
  // There is nothing to pick from now
  expect(view.root.findAllByType(Picker)).toHaveLength(0);
});

test('the picker finds a mode, opens its tab and closes', async () => {
  overview.settings.change_mode = 'alt+shift+KeyK';
  await open();
  const rows = () => picker().findAllByType('li').map((row) => row.findAll((node) => node.type === 'button' && node.props.title)[0]);
  expect(rows()).toHaveLength(0);
  await openPicker();
  expect(rows().map(({ props }) => props.title)).toEqual(['Voice to text', 'Message']);
  expect(screen()).toContain('switches to the next mode');
  await type('Find a mode', 'mess');
  expect(rows().map(({ props }) => props.title)).toEqual(['Message']);
  await act(async () => { rows()[0].props.onClick(); });
  await update();
  expect([selected(), rows().length]).toEqual(['Message', 0]);
  // The last search is over, and another order is that of the tabs too
  await openPicker();
  expect(rows()).toHaveLength(2);
  await choose('Move down', picker());
  expect(names()).toEqual(['Message', 'Voice to text']);
  // The question comes instead of the list
  await choose('Delete', picker());
  expect(rows()).toHaveLength(0);
  expect(screen()).toContain('The mode “Message” will be deleted.');
});
