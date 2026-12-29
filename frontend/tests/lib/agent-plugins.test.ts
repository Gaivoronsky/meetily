import { afterEach, beforeEach, expect, test } from 'bun:test';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

/** What Meetily writes into the folders of OpenCode and Pi, see src-tauri/src/agents/install.rs */
const plugins = join(import.meta.dir, '../../src-tauri/src/agents/plugins');
let folder: string;

/** Instead of Meetily: writes down what it is told, and answers when the test says so */
const HOOK = `#!/bin/sh
printf '%s\\n' "$*" >> "$2/calls"
cat > "$2/asked.new" && mv "$2/asked.new" "$2/asked"
trap 'touch "$2/stopped"; exit' TERM
while [ ! -e "$2/answer" ]; do sleep 0.02; done
cat "$2/answer"
`;
beforeEach(() => {
  folder = mkdtempSync(join(tmpdir(), "it's a plugin "));
  writeFileSync(join(folder, 'meetily'), HOOK, { mode: 0o755 });
});
afterEach(() => rmSync(folder, { recursive: true }));

const load = async (name: 'opencode' | 'pi') => {
  const text = readFileSync(join(plugins, `${name}.js`), 'utf8');
  expect(text.split('const COMMAND = []')).toHaveLength(2);
  const file = join(folder, `${name}.mjs`);
  writeFileSync(file, text.replace('const COMMAND = []', `const COMMAND = ${JSON.stringify([join(folder, 'meetily'), '--agent-hook', folder, name])}`));
  return (await import(file)).default;
};
const until = async (isTrue: () => boolean) => {
  for (let tries = 0; !isTrue(); tries++) {
    if (tries > 250) throw new Error('Nothing has happened');
    await Bun.sleep(20);
  }
};
const asked = async () => {
  await until(() => existsSync(join(folder, 'asked')));
  const request = JSON.parse(readFileSync(join(folder, 'asked'), 'utf8'));
  rmSync(join(folder, 'asked'));
  return request;
};
const answer = (value: unknown) => writeFileSync(join(folder, 'answer'), value === null ? '' : JSON.stringify(value));
const calls = () => existsSync(join(folder, 'calls')) ? readFileSync(join(folder, 'calls'), 'utf8').split('\n').length - 1 : 0;

type Session = { id: string; parentID?: string; projectID?: string; location: { directory: string }; status: string };

/** As much of a terminal of OpenCode as the plugin uses: https://opencode.ai/docs/build/plugins/cli/ */
const openCode = async () => {
  const listeners = new Map<string, (event: any) => void>();
  const sent: unknown[][] = [];
  const session = (id: string, parentID?: string): Session => ({ id, parentID, projectID: 'prj_1', location: { directory: `/work/${id}` }, status: 'idle' });
  const sessions = [session('main'), session('helper', 'main'), session('grandchild', 'helper'), session('elsewhere')];
  const messages: any[] = [
    { type: 'assistant', id: 'm1', content: [{ type: 'text', text: 'Before' }] },
    { type: 'assistant', id: 'm2', content: [{ type: 'reasoning', text: 'Hm' }, { type: 'text', text: 'Done.' }, { type: 'tool', id: 't1', state: { status: 'running', input: { command: 'git push' } } }, { type: 'tool', id: 't2', state: { status: 'running', input: { path: '/a', 'asks for': 'more' } } }] },
    { type: 'user', id: 'm3', text: 'Thanks' },
  ];
  const root = (id: string): string => {
    const parentID = sessions.find((other) => other.id === id)?.parentID;
    return parentID ? root(parentID) : id;
  };
  const send = (name: string) => async (...input: unknown[]) => { sent.push([name, ...input]); };
  const stop = (await load('opencode')).setup({
    client: { session: { prompt: send('prompt') }, permission: { reply: send('permission') } },
    ui: { router: { current: () => ({ type: 'session', sessionID: 'main' }) }, tabs: { enabled: () => false, list: () => [] } },
    data: {
      on: (type: string, handler: (event: any) => void) => { listeners.set(type, handler); return () => listeners.delete(type); },
      session: {
        root, get: (id: string) => sessions.find((other) => other.id === id), status: (id: string) => sessions.find((other) => other.id === id)?.status,
        family: (id: string) => sessions.filter((other) => root(other.id) === root(id)).map((other) => other.id),
        message: { sync: async () => {}, list: () => messages, get: (_: string, id: string) => messages.find((message) => message.id === id) },
        form: { reply: send('form') },
      },
    },
  });
  return { sent, sessions, listeners, stop, tell: (type: string, data: unknown, location?: unknown) => listeners.get(type)?.({ data, location }) };
};

test('OpenCode has finished, and the answer is the next message', async () => {
  const { tell, sent, sessions, stop } = await openCode();
  tell('session.execution.succeeded', { sessionID: 'main' });
  expect(await asked()).toEqual({ session_id: 'main', cwd: '/work/main', hook_event_name: 'Stop', last_assistant_message: 'Done.' });
  expect(readFileSync(join(folder, 'calls'), 'utf8')).toBe(`--agent-hook ${folder} opencode\n`);
  answer({ text: 'Now the tests' });
  await until(() => sent.length > 0);
  expect(sent).toEqual([['prompt', { sessionID: 'main', text: 'Now the tests' }]]);
  // A helper reports to its session, one that still works wakes it again, and another terminal shows the other session
  tell('session.execution.succeeded', { sessionID: 'helper' });
  tell('session.execution.succeeded', { sessionID: 'elsewhere' });
  sessions[1].status = 'running';
  tell('session.execution.succeeded', { sessionID: 'main' });
  await Bun.sleep(150);
  expect(calls()).toBe(1);
  // A helper of a helper reports to that one, so nothing more would come for this session
  rmSync(join(folder, 'answer'));
  sessions[1].status = 'idle';
  sessions[2].status = 'running';
  tell('session.execution.succeeded', { sessionID: 'main' });
  expect(await asked()).toMatchObject({ hook_event_name: 'Stop', session_id: 'main' });
  stop();
});

test('a permission of OpenCode shows all of the tool, also of a helper, and is allowed once', async () => {
  const { tell, sent, stop } = await openCode();
  const request = { id: 'per_1', sessionID: 'helper', action: 'shell', resources: ['git push *'], source: { type: 'tool', messageID: 'm2', id: 't1' } };
  tell('permission.asked', request);
  const input = await asked();
  expect(input).toMatchObject({ hook_event_name: 'PermissionRequest', session_id: 'helper', tool_name: 'shell' });
  expect(input.tool_input).toEqual({ command: 'git push', 'asks for': ['git push *'] });
  answer({ decision: 'reject', message: 'Not today' });
  await until(() => sent.length > 0);
  expect(sent).toEqual([['permission', { sessionID: 'helper', requestID: 'per_1', decision: 'reject', message: 'Not today' }]]);
  // Nobody can decide about a tool that is not known, or whose field the card would hide
  tell('permission.asked', { ...request, id: 'per_2', source: { type: 'tool', messageID: 'm9', id: 't9' } });
  tell('permission.asked', { ...request, id: 'per_3', source: { type: 'tool', messageID: 'm2', id: 't2' } });
  await Bun.sleep(150);
  expect(calls()).toBe(1);
  stop();
});

test('what OpenCode would save for good reaches the card as it is, and "always" is its own word', async () => {
  const { tell, sent, sessions, stop } = await openCode();
  const request = { id: 'per_1', sessionID: 'main', action: 'shell', resources: ['git push'], save: ['git push *'], source: { type: 'tool', messageID: 'm2', id: 't1' } };
  tell('permission.asked', request);
  const input = await asked();
  expect(input.permission_suggestions).toEqual([{ type: 'save', action: 'shell', resources: ['git push *'] }]);
  expect(input.tool_input).toEqual({ command: 'git push', 'asks for': ['git push'] });
  answer({ decision: 'always' });
  await until(() => sent.length > 0);
  expect(sent).toEqual([['permission', { sessionID: 'main', requestID: 'per_1', decision: 'always' }]]);
  // Some it never saves, such as a command that it cannot read
  rmSync(join(folder, 'answer'));
  tell('permission.asked', { ...request, id: 'per_2', save: [] });
  expect((await asked()).permission_suggestions).toBeUndefined();
  // Older versions have one project for all folders without a repository, and the card could not say how far that goes
  for (const projectID of ['global', undefined]) {
    sessions[0].projectID = projectID;
    tell('permission.asked', { ...request, id: `per_${projectID}` });
    expect((await asked()).permission_suggestions).toBeUndefined();
  }
  stop();
});

test('the card goes if the user answers in the terminal, and nothing is sent', async () => {
  const { tell, sent, listeners, stop } = await openCode();
  tell('permission.asked', { id: 'per_1', sessionID: 'main', action: 'edit', resources: ['a.txt'] });
  await asked();
  tell('permission.replied', { sessionID: 'main', requestID: 'per_1', reply: 'once' });
  await until(() => existsSync(join(folder, 'stopped')));
  rmSync(join(folder, 'stopped'));
  tell('session.execution.failed', { sessionID: 'main', error: { type: 'provider', message: 'Overloaded' } });
  expect(await asked()).toMatchObject({ hook_event_name: 'StopFailure', error_details: 'Overloaded' });
  // Also if the plugin is switched off or the terminal closes
  stop();
  await until(() => existsSync(join(folder, 'stopped')));
  expect([sent, listeners.size]).toEqual([[], 0]);
});

test('questions of OpenCode get their answers in the form that they want', async () => {
  const { tell, sent, stop } = await openCode();
  const options = [{ value: 'Red', label: 'Red', description: 'loud' }, { value: 'Blue', label: 'Blue' }];
  const form = {
    id: 'frm_1', sessionID: 'main', title: 'Questions', metadata: { kind: 'question' },
    fields: [{ key: 'q0', type: 'string', title: 'Color', description: 'Which color?', options, custom: true }, { key: 'q1', type: 'multiselect', description: 'Which others?', options, custom: true }],
  };
  // The password of a server is nothing for a card
  tell('form.created', { form: { ...form, id: 'frm_0', metadata: undefined } });
  tell('form.created', { form }, { directory: '/work/main' });
  const { tool_input } = await asked();
  expect(tool_input.questions).toEqual([
    { question: 'Which color?', options: [{ label: 'Red', description: 'loud' }, { label: 'Blue', description: '' }], multiSelect: false },
    { question: 'Which others?', options: [{ label: 'Red', description: 'loud' }, { label: 'Blue', description: '' }], multiSelect: true },
  ]);
  answer({ answers: ['Green', 'Red, Blue'] });
  await until(() => sent.length > 0);
  expect(sent).toEqual([['form', { sessionID: 'main', formID: 'frm_1', answer: { q0: 'Green', q1: ['Red, Blue'] } }, { directory: '/work/main' }]]);
  expect(calls()).toBe(1);
  stop();
});

/** As much of Pi as the extension uses: https://pi.dev/docs/latest/extensions */
const startPi = async (message: Record<string, unknown>, mode = 'tui') => {
  const listeners = new Map<string, (event: any, ctx: any) => void>();
  const sent: string[] = [];
  const entries = [{ type: 'message', message: { role: 'assistant', ...message } }, { type: 'message', message: { role: 'toolResult', content: [] } }, { type: 'label' }];
  const ctx = { mode, cwd: '/work', sessionManager: { getSessionId: () => 's1', getBranch: () => entries } };
  (await load('pi'))({ on: (type: string, handler: any) => { listeners.set(type, handler); }, sendUserMessage: (text: string) => { sent.push(text); } });
  return { sent, tell: (type: string, event = {}) => listeners.get(type)?.(event, ctx) };
};

test('Pi has finished, and the answer is the next message', async () => {
  const { tell, sent } = await startPi({ content: [{ type: 'thinking', thinking: 'Hm' }, { type: 'text', text: 'Готово' }], stopReason: 'stop' });
  // It does not wait for the answer
  expect(tell('agent_settled', { aborted: false })).toBeUndefined();
  expect(await asked()).toEqual({ session_id: 's1', cwd: '/work', hook_event_name: 'Stop', last_assistant_message: 'Готово' });
  answer({ text: 'Дальше' });
  await until(() => sent.length > 0);
  expect(sent).toEqual(['Дальше']);
  // What the user has stopped is not told
  tell('agent_settled', { aborted: true });
  await Bun.sleep(150);
  expect(calls()).toBe(1);
});

test('Pi goes on in the terminal, tells errors and the questions of its extensions', async () => {
  const { tell, sent } = await startPi({ content: [], stopReason: 'error', errorMessage: '429' });
  tell('agent_settled');
  expect(await asked()).toMatchObject({ hook_event_name: 'StopFailure', error_details: '429' });
  tell('agent_start');
  await until(() => existsSync(join(folder, 'stopped')));
  tell('ui_prompt_start', { reason: 'ui_prompt', kind: 'confirm', title: 'Allow rm?' });
  expect(await asked()).toMatchObject({ hook_event_name: 'Notification', notification_type: 'ui_prompt', message: 'Allow rm?' });
  tell('session_shutdown');
  expect(sent).toEqual([]);
});

test('nobody is told by a Pi that no person sits in front of, and a missing Meetily does no harm', async () => {
  const print = await startPi({ content: [], stopReason: 'stop' }, 'print');
  print.tell('agent_settled');
  await Bun.sleep(150);
  expect(calls()).toBe(0);
  const { tell, sent } = await startPi({ content: [], stopReason: 'stop' });
  rmSync(join(folder, 'meetily'));
  tell('agent_settled');
  await Bun.sleep(150);
  expect(sent).toEqual([]);
});
