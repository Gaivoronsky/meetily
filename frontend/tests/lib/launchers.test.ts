import { afterAll, beforeAll, expect, test } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const folder = join(import.meta.dir, '../../../scripts/launchers/raycast');
const scripts = readdirSync(folder);
const help = readFileSync(join(import.meta.dir, '../../src-tauri/src/cli.rs'), 'utf8').split('const HELP: &str = "')[1].split('";')[0];
let home: string;

/** A command that only writes down its arguments, in a home folder of its own */
beforeAll(() => {
  home = mkdtempSync(join(tmpdir(), 'launchers it\'s '));
  mkdirSync(join(home, '.local/bin'), { recursive: true });
  writeFileSync(join(home, '.local/bin/meetily'), '#!/bin/sh\nfor word; do printf "%s\\0" "$word"; done > "$HOME/called"\necho done\n', { mode: 0o755 });
});
afterAll(() => rmSync(home, { recursive: true }));

const run = (script: string, args: string[], where = home) =>
  spawnSync(join(folder, script), args, { env: { ...process.env, HOME: where }, encoding: 'utf8' });

test('what was typed is one argument and nothing else', () => {
  const typed = '"; touch "$HOME/bad"; $(touch "$HOME/bad") `touch "$HOME/bad"` * \'\\';
  for (const script of scripts) {
    const { status, stdout } = run(script, [typed]);
    expect([script, status, stdout]).toEqual([script, 0, 'done\n']);
    const [command, ...rest] = readFileSync(join(home, 'called'), 'utf8').split('\0').slice(0, -1);
    const takesText = readFileSync(join(folder, script), 'utf8').includes('@raycast.argument1');
    // The last dictation
    const which = command === 'again' ? ['1'] : [];
    expect([script, ...rest]).toEqual([script, ...which, ...(takesText ? [typed] : [])]);
    expect(help).toMatch(new RegExp(`^ {2}(start, )?${command}\\b`, 'm'));
  }
  expect(existsSync(join(home, 'bad'))).toBe(false);
});

/** They need the JavaScript of macOS */
const onMac = test.if(existsSync('/usr/bin/osascript'));
const alfred = (script: string, args: string[], answer: unknown) => {
  const where = mkdtempSync(join(home, 'alfred '));
  mkdirSync(join(where, '.local/bin'), { recursive: true });
  writeFileSync(join(where, 'answer'), JSON.stringify(answer));
  writeFileSync(join(where, '.local/bin/meetily'), '#!/bin/sh\nfor word; do printf "%s\\0" "$word"; done > "$HOME/called"\ncat "$HOME/answer"\n', { mode: 0o755 });
  const { status, stdout } = spawnSync(join(folder, '../alfred', script), args, { env: { ...process.env, HOME: where }, encoding: 'utf8' });
  expect(status).toBe(0);
  return { items: JSON.parse(stdout).items, called: readFileSync(join(where, 'called'), 'utf8').split('\0').slice(0, -1) };
};

onMac('Alfred gets the modes as a list', () => {
  const { items, called } = alfred('meetily-modes.sh', [], [{ id: 'a', name: 'It\'s "$HOME"', active: false }, { id: 'b', name: 'Mail', active: true }]);
  expect(called).toEqual(['modes', '--json']);
  expect(items).toEqual([
    { title: 'It\'s "$HOME"', subtitle: '', arg: 'a', autocomplete: 'It\'s "$HOME"' }, { title: 'Mail', subtitle: 'Active', arg: 'b', autocomplete: 'Mail' },
  ]);
});

onMac('Alfred gets the dictations that were found, with their whole text', () => {
  const typed = '"; $(false) \'';
  const found = [{ id: '1', created_at: '2026-12-01T10:00:00Z', app_name: 'Mail', mode_name: 'Message', raw_text: 'uh hello', result: 'Hello,\n\nAnna' }, { id: '2', created_at: '2026-12-01T10:00:00Z', app_name: null, mode_name: 'Note', raw_text: 'milk', result: null }, { id: '3', created_at: '2026-12-01T10:00:00Z', app_name: null, mode_name: 'Note', raw_text: '', result: null }];
  const { items, called } = alfred('meetily-search.sh', [typed], found);
  expect(called).toEqual(['search', typed, '--json']);
  expect(items[0]).toMatchObject({ title: 'Hello, Anna', arg: 'Hello,\n\nAnna', variables: { id: '1' } });
  expect(items[0].subtitle).toEndWith(', Mail, Message');
  // The third one was silent
  expect([items.length, items[1].arg, items[1].subtitle.includes('null')]).toEqual([2, 'milk', false]);
  // More than macOS takes as an argument
  const segments = 'x'.repeat(1_200_000);
  expect(alfred('meetily-search.sh', [''], [{ ...found[1], raw_text: 'молоко', segments }]).items[0].arg).toBe('молоко');
  expect(alfred('meetily-search.sh', ['x'], []).items).toEqual([{ title: 'Nothing found', valid: false }]);
});

test('without the command Alfred shows how to get it', () => {
  for (const script of readdirSync(join(folder, '../alfred'))) {
    const { stdout } = spawnSync(join(folder, '../alfred', script), ['x'], { env: { ...process.env, HOME: join(home, 'nobody') }, encoding: 'utf8' });
    expect(JSON.parse(stdout).items[0]).toMatchObject({ valid: false, title: expect.stringContaining('Settings > General') });
  }
});

test('every command has what Raycast needs, and says so if the command is not there', () => {
  expect(scripts.length).toBeGreaterThan(0);
  for (const script of scripts) {
    const text = readFileSync(join(folder, script), 'utf8');
    for (const line of ['schemaVersion 1', 'title \\S', 'mode (silent|compact|fullOutput)', 'packageName Meetily']) {
      expect(text).toMatch(new RegExp(`^# @raycast\\.${line}`, 'm'));
    }
    const { status, stdout } = run(script, ['x'], join(home, 'nobody'));
    expect(status).toBe(1);
    expect(stdout).toContain('Settings > General');
  }
});
