// Collects the licenses of everything from others that is built into the app. They want their text in every copy.
// usage, after the packages are installed: node scripts/third-party-licenses.mjs <target triple> <file>
import { execFileSync } from 'node:child_process';
import { readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

const root = join(import.meta.dirname, '..');
const [target, file] = process.argv.slice(2);
if (!file) throw new Error('usage: node scripts/third-party-licenses.mjs <target triple> <file>');
const run = (program, args, cwd) => JSON.parse(execFileSync(program, args, { cwd, encoding: 'utf8', maxBuffer: 2 ** 30, stdio: ['ignore', 'pipe', 'ignore'] }));
const IS_LICENSE = /^(licen[cs]e|copying|copyright|notice|unlicense|thirdpartynotices)/i;

/** Also those of the C and C++ code that some packages have in a folder below */
function textsIn(folder, depth) {
  const texts = [];
  for (const name of readdirSync(folder)) {
    const path = join(folder, name);
    const isFolder = statSync(path, { throwIfNoEntry: false })?.isDirectory();
    if (isFolder && depth > 0 && name !== 'node_modules' && name !== 'target') texts.push(...textsIn(path, depth - 1));
    if (isFolder === false && IS_LICENSE.test(name) && !/\.(rs|js|ts|json)$/.test(name)) texts.push(readFileSync(path, 'utf8').trim());
  }
  return texts;
}

function rustPackages() {
  const metadata = run('cargo', ['metadata', '--format-version=1', '--locked', '--filter-platform', target], root);
  const packages = new Map(metadata.packages.map((one) => [one.id, one]));
  const nodes = new Map(metadata.resolve.nodes.map((one) => [one.id, one]));
  const found = new Set();
  const visit = (id) => {
    if (found.has(id)) return;
    found.add(id);
    // What only builds or tests the app is not in it
    for (const { pkg, dep_kinds } of nodes.get(id).deps) if (dep_kinds.some(({ kind }) => kind === null)) visit(pkg);
  };
  metadata.workspace_members.forEach(visit);
  return [...found].filter((id) => !metadata.workspace_members.includes(id)).map((id) => packages.get(id)).map((one) => ({
    name: `${one.name} ${one.version}`, license: one.license ?? 'see below', from: one.repository, folder: dirname(one.manifest_path), depth: 3,
  }));
}

function webPackages() {
  const byLicense = run('pnpm', ['licenses', 'list', '--prod', '--json'], join(root, 'frontend'));
  return Object.values(byLicense).flat().flatMap((one) => one.paths.map((folder, index) => ({
    name: `${one.name} ${one.versions[index] ?? ''}`.trim(), license: one.license, from: one.homepage, folder, depth: 0,
  })));
}

/** Comes ready with ort-sys, which has only the license of its own code */
const onnxRuntime = { name: 'ONNX Runtime', license: 'MIT', from: 'https://github.com/microsoft/onnxruntime' };

const packages = [...rustPackages(), ...webPackages(), onnxRuntime].sort((one, other) => one.name.localeCompare(other.name, 'en'));
const users = new Map();
for (const one of packages.filter(({ folder }) => folder)) for (const text of new Set(textsIn(one.folder, one.depth))) users.set(text, [...(users.get(text) ?? []), one.name]);
const mit = readFileSync(join(root, 'LICENSE.md'), 'utf8').trim();
users.set(mit.replace(/(?:Copyright .*\n)+/, 'Copyright (c) Microsoft Corporation\n'), [onnxRuntime.name]);
const line = '-'.repeat(80);
writeFileSync(file, [
  'Tandem contains the work of many others. These are the packages, and the texts of their licenses below.', '',
  ...packages.map(({ name, license, from }) => `${name}: ${license}${from ? `, ${from}` : ''}`), '',
  ...[...users].flatMap(([text, names]) => [line, names.join(', '), line, '', text, '']),
].join('\n'));
const silent = packages.filter(({ name }) => ![...users.values()].some((names) => names.includes(name)));
console.log(`${packages.length} packages, ${users.size} texts. Without a text of their own: ${silent.length}`);
if (process.env.SHOW_SILENT) console.log(silent.map(({ name, license }) => `${name} (${license})`).join('\n'));
