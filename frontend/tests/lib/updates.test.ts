import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterAll, beforeAll, expect, test } from 'bun:test';

const root = join(import.meta.dir, '../../..');
const read = (file: string) => readFileSync(join(root, file), 'utf8');
const config = JSON.parse(read('frontend/src-tauri/tauri.conf.json'));
const fromBase64 = (text: string) => Buffer.from(text, 'base64').toString('utf8');

// Somebody who builds Tandem himself would get the public app in its place
test('the source has no address for updates, and the page no permission for them', () => {
  expect(config.plugins.updater.endpoints).toEqual([]);
  expect(config.bundle.createUpdaterArtifacts).toBeFalse();
  const { capabilities } = config.app.security;
  expect(JSON.stringify(capabilities)).toContain('store:default');
  expect(JSON.stringify(capabilities)).not.toMatch(/updater|process:/);
  expect(read('frontend/package.json')).not.toContain('plugin-updater');
  // Whoever looks for a new version asks only Tandem itself
  expect(read('frontend/src-tauri/src/updates/mod.rs')).toContain('tauri_plugin_updater');
});

test('the address is in the script for a release, which wants a real key', () => {
  const script = read('scripts/release-macos.sh');
  expect(script).toContain('address=https://github.com/Gaivoronsky/tandem/releases/latest/download/latest.json\n');
  expect(script).toContain('PUBLIC_KEY_OF_TANDEM');
  // A build runs the code of many others, and the key is for none of them
  expect(script.match(/.*(PRIVATE_KEY|signer|update-files).*/g)).toEqual([
    'unset TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PATH TAURI_SIGNING_PRIVATE_KEY_PASSWORD',
    expect.stringMatching(/^echo /),
  ]);
  const { pubkey } = config.plugins.updater;
  if (pubkey !== 'PUBLIC_KEY_OF_TANDEM') expect(fromBase64(pubkey)).toMatch(/^untrusted comment: .*\n[A-Za-z0-9+/]{56}\n$/);
});

test('no private key is in the repository', () => {
  const files = Bun.spawnSync(['git', 'ls-files', '-z', '--cached', '--others', '--exclude-standard'], { cwd: root }).stdout.toString().split('\0').filter(Boolean);
  expect(files).toContain('scripts/release-macos.sh');
  // The first line of such a file, and the same as Tauri writes it
  const marks = ['encrypted secret key', Buffer.from('untrusted comment: rsign encrypted').toString('base64').slice(0, 40)];
  const own = 'frontend/tests/lib/updates.test.ts';
  const found = files.filter((file) => file !== own && Bun.file(join(root, file)).size < 10_000 && marks.some((mark) => read(file).includes(mark)));
  expect(found).toEqual([]);
});

/** A repository with a key of its own, made while the test runs */
const place = mkdtempSync(join(tmpdir(), 'tandem-updates-'));
const at = (name: string) => join(place, name);
const run = (command: string[], env: Record<string, string> = {}) => {
  const { exitCode, stdout, stderr } = Bun.spawnSync(command, { env: { ...process.env, CI: 'true', ...env } });
  return { isGood: exitCode === 0, out: stdout.toString(), error: stderr.toString() };
};
const tauri = join(root, 'frontend/node_modules/.bin/tauri');
const newKey = (name: string) => run([tauri, 'signer', 'generate', '--ci', '-p', 'made up', '-w', at(name)]);
const sign = (file: string, key: string) => run([tauri, 'signer', 'sign', at(file)], { TAURI_SIGNING_PRIVATE_KEY_PATH: at(key), TAURI_SIGNING_PRIVATE_KEY_PASSWORD: 'made up' });
const latest = (archive: string, notes = 'notes.md') => run(['node', at('scripts/latest-json.mjs'), at(archive), '1.2.3', at(notes)]);

beforeAll(() => {
  mkdirSync(at('frontend/src-tauri'), { recursive: true });
  cpSync(join(root, 'scripts/latest-json.mjs'), at('scripts/latest-json.mjs'));
  for (const name of ['key', 'other']) expect(newKey(name)).toMatchObject({ isGood: true });
  writeFileSync(at('frontend/src-tauri/tauri.conf.json'), JSON.stringify({ plugins: { updater: { pubkey: readFileSync(at('key.pub'), 'utf8') } } }));
  writeFileSync(at('a.tar.gz'), 'the archive');
  writeFileSync(at('notes.md'), '\n## New\n\n- "Faster"\n');
  writeFileSync(at('empty.md'), '\n');
});
afterAll(() => rmSync(place, { recursive: true }));

test('latest.json has what the installed apps ask for', () => {
  expect(sign('a.tar.gz', 'key').isGood).toBeTrue();
  const { isGood, out } = latest('a.tar.gz');
  expect(isGood).toBeTrue();
  expect(JSON.parse(out)).toEqual({
    version: '1.2.3', notes: '## New\n\n- "Faster"', pub_date: expect.stringMatching(/^\d{4}-\d\d-\d\dT[\d:.]+Z$/),
    platforms: { 'darwin-aarch64': { signature: readFileSync(at('a.tar.gz.sig'), 'utf8').trim(), url: 'https://github.com/Gaivoronsky/tandem/releases/download/v1.2.3/a.tar.gz' } },
  });
  expect(latest('a.tar.gz', 'empty.md')).toMatchObject({ isGood: false, out: '', error: expect.stringContaining('The notes are empty') });
});

test('what was not signed with the key of the repository gets no latest.json', () => {
  const refused = { isGood: false, out: '', error: expect.stringContaining('The signature does not fit') };
  sign('a.tar.gz', 'other');
  expect(latest('a.tar.gz')).toMatchObject(refused);
  sign('a.tar.gz', 'key');
  writeFileSync(at('a.tar.gz'), 'another archive');
  expect(latest('a.tar.gz')).toMatchObject(refused);
  // The comment says for which file it is, and is signed too
  sign('a.tar.gz', 'key');
  const signature = fromBase64(readFileSync(at('a.tar.gz.sig'), 'utf8'));
  writeFileSync(at('a.tar.gz.sig'), Buffer.from(signature.replace('file:a.tar.gz', 'file:b.tar.gz')).toString('base64'));
  expect(latest('a.tar.gz')).toMatchObject(refused);
  writeFileSync(at('frontend/src-tauri/tauri.conf.json'), JSON.stringify(config));
  if (config.plugins.updater.pubkey === 'PUBLIC_KEY_OF_TANDEM') expect(latest('a.tar.gz').error).toContain('There is no public key');
});
