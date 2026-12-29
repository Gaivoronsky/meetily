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
    expect([script, ...rest]).toEqual(takesText ? [script, typed] : [script]);
    expect(help).toMatch(new RegExp(`^ {2}(start, )?${command}\\b`, 'm'));
  }
  expect(existsSync(join(home, 'bad'))).toBe(false);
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
