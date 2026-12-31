import { afterEach, beforeEach, expect, spyOn, test as testOfBun } from 'bun:test';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

/** These tests start programs. On a busy computer that takes seconds, and only something that never happens is an error. */
const LONGEST = 120_000;
const test = (name: string, work: () => void | Promise<void>) => testOfBun(name, work, LONGEST);

/** What Tandem writes into the folders of OpenCode, Pi and DeepSeek Harness, see src-tauri/src/agents/install.rs */
const plugins = join(import.meta.dir, '../../src-tauri/src/agents/plugins');
let folder: string;
/** What a test has changed outside of itself */
let undo = () => {};

/** Instead of Tandem: writes down what it is told, and answers when the test says so */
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
afterEach(() => {
  undo();
  undo = () => {};
  rmSync(folder, { recursive: true });
});

const load = async (name: 'opencode' | 'pi' | 'deepseek') => {
  const text = readFileSync(join(plugins, `${name}.js`), 'utf8');
  expect(text.split('const COMMAND = []')).toHaveLength(2);
  const file = join(folder, `${name}.mjs`);
  writeFileSync(file, text.replace('const COMMAND = []', `const COMMAND = ${JSON.stringify([join(folder, 'meetily'), '--agent-hook', folder, name])}`));
  return (await import(file)).default;
};
const until = async (isTrue: () => boolean) => {
  // Before the limit of the test, so that this is what one reads
  for (const end = performance.now() + LONGEST / 2; !isTrue(); await Bun.sleep(20)) {
    if (performance.now() > end) throw new Error('Nothing has happened');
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

test('nobody is told by a Pi that no person sits in front of, and a missing Tandem does no harm', async () => {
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

/**
 * As much of DeepSeek Harness as the plugin uses, with the events in the order of
 * https://github.com/deepseek-ai/deepseek-harness/blob/master/docs/agent-lifecycle.md. Its time stands still: `pass` lets the timers end.
 */
const startDeepSeek = async (services: Record<string, unknown> = { webServer: {} }) => {
  const listeners = new Map<string, (...input: any[]) => void>();
  const timers = new Map<object, () => void>();
  const wait = spyOn(globalThis, 'setTimeout').mockImplementation(((run: () => void, time: number) => {
    // Long enough for what goes on by itself
    expect(time).toBeGreaterThanOrEqual(1000);
    const timer = {};
    timers.set(timer, run);
    return timer;
  }) as any);
  const stop = spyOn(globalThis, 'clearTimeout').mockImplementation(((timer: object) => { timers.delete(timer); }) as any);
  const ssh = { SSH_CONNECTION: process.env.SSH_CONNECTION, SSH_TTY: process.env.SSH_TTY };
  Object.keys(ssh).forEach((name) => delete process.env[name]);
  let dispose = () => {};
  undo = () => {
    // Otherwise its hooks wait for ever
    dispose();
    wait.mockRestore();
    stop.mockRestore();
    Object.entries(ssh).forEach(([name, value]) => { if (value === undefined) delete process.env[name]; else process.env[name] = value; });
  };
  const plugin = await load('deepseek');
  plugin.apply({ on: (type: string, handler: any) => { listeners.set(type, handler); }, get: (name: string) => services[name], effect: (run: () => () => void) => { dispose = run(); } });
  const session = (id: string, header = {}) => ({ id, header: { id, cwd: `/work/${id}`, ...header } });
  const status = (of: any, now: string) => listeners.get('agent/status')?.({ agent: { session: of }, status: now });
  const log = (of: any, type: string, data: object = {}) => listeners.get('session/event')?.(of, { type, data });
  const say = (of: any, ...texts: string[]) => log(of, 'assistant/message', { message: { role: 'assistant', content: [{ type: 'reasoning', text: 'Hm' }, ...texts.map((text) => ({ type: 'text', text }))] } });
  const pause = (of: any, id: string, ended = false) => listeners.get(ended ? 'agent/resumed' : 'agent/paused')?.({ agent: { session: of }, id });
  /** A whole turn, from the message of the user to the end */
  const run = (of: any, reason: object = { kind: 'completed' }, text = 'Done.') => {
    status(of, 'running');
    log(of, 'turn/start');
    say(of, text);
    log(of, 'turn/end', { reason });
    status(of, 'idle');
  };
  const pass = () => { const due = [...timers.values()]; timers.clear(); due.forEach((end) => end()); return due.length; };
  return { listeners, main: session('main'), session, status, log, say, pause, run, pass, dispose: () => dispose() };
};

test('DeepSeek Harness finds the plugin through a row in the list of the user', () => {
  const row = readFileSync(join(plugins, 'deepseek.yml'), 'utf8');
  const insert = { insert: [{ id: 'tandem', name: './tandem/plugin.mjs' }] };
  expect(Bun.YAML.parse(row)).toEqual([insert]);
  // The rows of the user stand behind it
  expect(Bun.YAML.parse(`${row}# Mine\n- id: tool-session-control\n  disabled: false\n`)).toEqual([insert, { id: 'tool-session-control', disabled: false }]);
});

test('DeepSeek Harness has finished, and the card goes when the session goes on', async () => {
  const { main, status, log, say, run, pass } = await startDeepSeek();
  status(main, 'running');
  log(main, 'turn/start');
  say(main, 'First I look at it');
  say(main, 'All tests', 'pass.');
  // The last one had only calls of tools
  say(main);
  log(main, 'turn/end', { reason: { kind: 'completed' } });
  expect(pass()).toBe(0);
  // Nothing waits for the hook
  expect(status(main, 'idle')).toBeUndefined();
  expect(pass()).toBe(1);
  expect(await asked()).toEqual({ session_id: 'main', cwd: '/work/main', page: true, hook_event_name: 'Stop', last_assistant_message: 'All tests\npass.' });
  expect(readFileSync(join(folder, 'calls'), 'utf8')).toBe(`--agent-hook ${folder} deepseek\n`);
  status(main, 'running');
  await until(() => existsSync(join(folder, 'stopped')));
  log(main, 'turn/start');
  log(main, 'turn/end', { reason: { kind: 'error', error: { message: 'Overloaded', code: 'SERVER' } } });
  status(main, 'idle');
  pass();
  // Nothing from the turn before
  expect(await asked()).toEqual({ session_id: 'main', cwd: '/work/main', page: true, hook_event_name: 'StopFailure', error_details: 'Overloaded' });
  run(main, { kind: 'max-tokens' }, 'Cut');
  pass();
  expect(await asked()).toMatchObject({ hook_event_name: 'Stop', last_assistant_message: 'Cut' });
  // The second of two turns has said nothing
  status(main, 'running');
  for (const text of ['First', '']) {
    log(main, 'turn/start');
    say(main, text);
    log(main, 'turn/end', { reason: { kind: 'completed' } });
  }
  status(main, 'idle');
  pass();
  expect(await asked()).toMatchObject({ hook_event_name: 'Stop', last_assistant_message: '' });
});

test('DeepSeek Harness has not finished while something goes on, and the user knows what they have stopped', async () => {
  const { main, session, status, listeners, run, pass } = await startDeepSeek();
  run(main, { kind: 'aborted', reason: { kind: 'user' } });
  expect(pass()).toBe(0);
  run(main, { kind: 'blocked' });
  expect(pass()).toBe(0);
  // Work without a turn, such as a shorter history
  status(main, 'running');
  status(main, 'idle');
  expect(pass()).toBe(0);
  // The next message was in the queue already
  run(main);
  status(main, 'running');
  expect(pass()).toBe(0);
  status(main, 'idle');
  // The report of a helper wakes the session again
  const helper = session('helper', { origin: 'subagent', parentSession: 'main' });
  status(helper, 'running');
  run(main);
  expect(pass()).toBe(0);
  run(helper);
  expect(pass()).toBe(0);
  run(main);
  expect(pass()).toBe(1);
  await asked();
  // One that is another program
  const other = { runId: 'r1', id: 'x', parentSessionId: 'main', local: false };
  listeners.get('subagent/start')?.(other);
  run(main);
  expect(pass()).toBe(0);
  listeners.get('subagent/end')?.(other);
  // A copy of a session is one of the user
  run(session('rewound', { origin: 'rewind', parentSession: 'main' }));
  run(main);
  expect(pass()).toBe(2);
});

test('a permission and a question of DeepSeek Harness are told until they are answered', async () => {
  const { main, session, status, log, pause, pass } = await startDeepSeek();
  status(main, 'running');
  log(main, 'turn/start');
  log(main, 'approval/asked', { id: 'a1', toolName: 'bash', reason: 'Writes outside of the folder' });
  pause(main, 'p1');
  pass();
  expect(await asked()).toEqual({
    session_id: 'main', cwd: '/work/main', page: true, hook_event_name: 'Notification', notification_type: 'ui_prompt',
    message: 'It needs your permission to use bash.\nWrites outside of the folder',
  });
  pause(main, 'p1', true);
  await until(() => existsSync(join(folder, 'stopped')));
  // Something has answered at once
  pause(main, 'p2');
  pause(main, 'p2', true);
  expect(pass()).toBe(0);
  const questions = [{ id: 'q', question: 'Which color?', options: [{ label: 'Blue' }] }];
  log(main, 'tool/call', { name: 'ask_user_question', arguments: JSON.stringify({ questions }) });
  pause(main, 'p3');
  pass();
  expect(await asked()).toMatchObject({ hook_event_name: 'PreToolUse', tool_name: 'ask_user_question', tool_input: { questions } });
  // Nobody knows what this is about: not the question that was told, and not that of the step before
  const unknown = { session_id: 'main', cwd: '/work/main', page: true, hook_event_name: 'Notification', notification_type: 'ui_prompt' };
  pause(main, 'p3', true);
  pause(main, 'p3b');
  pass();
  expect(await asked()).toEqual(unknown);
  log(main, 'tool/call', { name: 'ask_user_question', arguments: '{"questions' });
  log(main, 'tool/call', { name: 'ask_user_question', arguments: JSON.stringify({ questions }) });
  log(main, 'step/end');
  pause(main, 'p4');
  pass();
  expect(await asked()).toEqual(unknown);
  // The page lets the model write programs, and their calls have an event of their own, with the input as it is
  log(main, 'tool/ptc-dispatch-start', { name: 'bash', arguments: { command: 'ls' } });
  log(main, 'tool/ptc-dispatch-start', { name: 'ask_user_question', arguments: { questions } });
  log(main, 'tool/ptc-dispatch', { name: 'bash' });
  pause(main, 'p4b');
  pass();
  expect(await asked()).toMatchObject({ hook_event_name: 'PreToolUse', tool_name: 'ask_user_question', tool_input: { questions } });
  // Over without a wait, in the same step: a call that has failed, and a permission that nobody was asked for
  log(main, 'tool/ptc-dispatch-start', { name: 'ask_user_question', arguments: { questions } });
  log(main, 'tool/ptc-dispatch', { name: 'ask_user_question', isError: true });
  pause(main, 'p4c');
  pass();
  expect(await asked()).toEqual(unknown);
  log(main, 'approval/asked', { id: 'a3', toolName: 'bash' });
  log(main, 'approval/decided', { id: 'a3', outcome: 'rejected' });
  pause(main, 'p4d');
  pass();
  expect(await asked()).toEqual(unknown);
  // A helper needs the user too
  const helper = session('helper', { origin: 'subagent', parentSession: 'main' });
  log(helper, 'turn/start');
  log(helper, 'approval/asked', { id: 'a2', toolName: 'edit' });
  pause(helper, 'p5');
  pass();
  expect(await asked()).toMatchObject({ session_id: 'helper', message: 'It needs your permission to use edit.' });
});

test('DeepSeek Harness is silent where nobody sits in front of it, and a missing Tandem does no harm', async () => {
  const headless = await startDeepSeek({});
  headless.run(headless.main);
  expect(headless.pass()).toBe(0);
  undo();
  const services: Record<string, unknown> = { webServer: {}, profileContext: { name: 'desktop' } };
  const { main, run, pass, dispose } = await startDeepSeek(services);
  process.env.SSH_CONNECTION = '192.0.2.1 1 192.0.2.2 22';
  run(main);
  expect(pass()).toBe(0);
  delete process.env.SSH_CONNECTION;
  // Its own program has a window of its own
  run(main);
  pass();
  expect(await asked()).toMatchObject({ page: false });
  // That program brings the command `dsh`, which runs on Electron as well, but opens the page
  services.profileContext = { name: 'web' };
  Object.defineProperty(process.versions, 'electron', { value: '39.0.0', configurable: true });
  run(main);
  pass();
  delete (process.versions as Record<string, string>).electron;
  expect(await asked()).toMatchObject({ page: true });
  dispose();
  await until(() => existsSync(join(folder, 'stopped')));
  rmSync(join(folder, 'meetily'));
  run(main);
  expect(pass()).toBe(1);
  // The error of the missing program comes later, and nobody but the plugin takes it
  await Bun.sleep(150);
  run(main);
  dispose();
  expect(pass()).toBe(0);
});
