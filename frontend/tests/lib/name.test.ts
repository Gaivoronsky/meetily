import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from 'bun:test';

const root = join(import.meta.dir, '../../..');
const read = (file: string) => readFileSync(join(root, file), 'utf8');

/** What people read, and the code with the texts of the app. Tests, and the notes of other projects, are nothing of that. */
const PLACES = [
  '*.md', 'docs/*.md', 'scripts/launchers/**/*', 'frontend/*.{md,sh,ps1,bat}', 'frontend/src/**/*.{ts,tsx,css}',
  'frontend/src-tauri/{tauri*.json,Info.plist,Cargo.toml}', 'frontend/src-tauri/templates/*', 'frontend/src-tauri/recording-window/*.swift',
  'frontend/src-tauri/src/**/*.{rs,js,yml}', '.github/*.md', '.github/ISSUE_TEMPLATE/*',
];
const NOT_READ = /LICENSE|\/tests\.rs$/;
const files = PLACES.flatMap((place) => [...new Bun.Glob(place).scanSync({ cwd: root, dot: true })]).filter((file) => !NOT_READ.test(file));

/** The old name: as a word, as the command in a terminal, and in links */
const OLD = /\bMeetily\b|“meetily”|\bmeetily:\/\/|(?<![\w/.$'"-])meetily (?:help|history|record|search|modes?|last|settings|again|read|doctor|mcp|<command>)\b/g;

/** Where it has to be: the file, the text and why */
const KEPT: Array<[RegExp, RegExp, string]> = [
  [/\.md$|About\.tsx$|feedback\/page\.tsx$|ISSUE_TEMPLATE/, /\[Meetily\]\(|(?:grew out|makers|members|issues|project|made from) (?:of )?Meetily\b|In Meetily too|If Meetily (?:itself|has)/gi, 'the project that this one is made from'],
  [/tauri\.conf\.json$/, /made from Meetily by Zackriya Solutions/g, 'the same in the description of the package'],
  [/\.(?:rs|md)$/, /Meetily pull request \d+/g, 'whose code it is'],
  [/pipeline\.rs$/, /Meetily Pro/g, 'a product of the original project'],
  [/DatabaseImport/, /previous Meetily (?:installation|folder)|select the Meetily folder/gi, 'its first versions had their data in another place'],
  [/\.md$/, /called Meetily\b/g, 'tells people of the old name what has become of it'],
  [/api_keys\/|DICTATION\.md$/, /Meetily API keys/g, 'the item in the keychain: another name is another item'],
  [/_engine\/|templates\/|MEETINGS\.md$/, /(?:push|join)\("Meetily"\)|Meetily[/\\]templates|folder `Meetily` in `~\/Library/g, 'a folder that is there already'],
  [/MEETINGS\.md$|architecture\.md$|target\.rs$/, /folder `Meetily`|OLD_NAME: &str = "Meetily"/g, 'the folder of moved data'],
  [/agents\/install\.rs$/, /installed as Meetily|text\.replace\("Tandem", "Meetily"\)/g, 'files of coding agents that are there already'],
  [/src\/cli\.rs$/, /head == "Meetily"|"# Made by Meetily"/g, 'the mark in commands that are there already'],
  [/claude\/extension\.rs$/, /"Meetily\.mcpb"|"Meetily TinyASR"/g, 'what Claude knows the extension by'],
  [/DICTATION\.md$|architecture\.md$/, /meetily:\/\//g, 'links that people have written down work for ever'],
];

/** Without the tests of Rust. They are not always at the end of the file. */
const RUST_TESTS = /^#\[cfg\((?:all\()?test\b.*\n(?:#\[.*\n)*(?:pub(?:\(\w+\))? )?mod \w+ \{\n[\s\S]*?^\}(?=\n\n|\n?(?![\s\S]))/gm;
const shown = (file: string) => (file.endsWith('.rs') ? read(file).replace(RUST_TESTS, '') : read(file));

test('the old name is only where it has to be', () => {
  const used = new Set<string>();
  const found = files.flatMap((file) => {
    let text = shown(file);
    for (const [where, what, why] of KEPT) {
      if (where.test(file)) text = text.replace(what, () => { used.add(why); return ''; });
    }
    return text.split('\n').filter((line) => line.match(OLD)).map((line) => `${file}: ${line.trim().slice(0, 160)}`);
  });
  expect(found).toEqual([]);
  // Nothing stays in the list that is not needed any more
  expect(KEPT.map(([, , why]) => why).filter((why) => !used.has(why))).toEqual([]);
  // The search has really looked at them
  for (const file of ['README.md', 'docs/DICTATION.md', 'frontend/src/components/About.tsx', 'frontend/src-tauri/src/tray.rs', 'frontend/src-tauri/Info.plist', '.github/ISSUE_TEMPLATE/config.yml']) expect(files).toContain(file);
});

/** The license wants the notice of the authors in every copy, and src-tauri/licenses is what a built app has of it */
test('a built app has the license with everybody who has the copyright', () => {
  expect(read('LICENSE.md')).toContain('Copyright (c) 2024 Zackriya Solutions');
  expect(read('frontend/src-tauri/licenses/MIT.txt')).toBe(read('LICENSE.md'));
  expect(JSON.parse(read('frontend/src-tauri/tauri.conf.json')).bundle.resources).toContain('licenses/*.txt');
});

/** People also build it with other identifiers, because their data and permissions hang on them. So the code asks the configuration. */
test('the code knows no identifier of the app, and the documents name the one of today', () => {
  const { identifier } = JSON.parse(read('frontend/src-tauri/tauri.conf.json'));
  const known = files.filter((file) => /\.(?:rs|swift|js|tsx?)$/.test(file) && /io\.github\.gaivoronsky|com\.meetily/.test(shown(file)));
  // What these apps record is no call
  expect(known).toEqual(['frontend/src-tauri/src/call_detection/apps.rs']);
  expect(shown(known[0])).toContain(`"${identifier}"`);
  for (const document of ['BUILDING', 'MEETINGS']) expect(read(`docs/${document}.md`)).toContain(`/Application Support/${identifier}\``);
});

/** Without it Tauri writes 10.13 into the app, and an older macOS would try to open it instead of saying what it needs */
test('the app asks for the macOS that it is built for, and the documents name the same', () => {
  const { minimumSystemVersion } = JSON.parse(read('frontend/src-tauri/tauri.conf.json')).bundle.macOS;
  expect(read('frontend/src-tauri/.cargo/config.toml')).toContain(`MACOSX_DEPLOYMENT_TARGET = { value = "${minimumSystemVersion}"`);
  for (const document of ['README.md', 'docs/BUILDING.md']) expect(read(document)).toContain(`macOS ${minimumSystemVersion} or later`);
});

/** With another value people would lose their data or permissions, or be asked for them again. See docs/architecture.md, "Names from Before". */
test('what installed apps are known by has not changed', () => {
  const tauri = (file: string) => read(`frontend/src-tauri/${file}`);
  const config = JSON.parse(tauri('tauri.conf.json'));
  expect([config.productName, config.identifier, config.mainBinaryName]).toEqual(['Tandem', 'io.github.gaivoronsky.tandem', undefined]);
  // From this macOS and Linux have the name of the program
  expect(tauri('Cargo.toml')).toStartWith('[package]\nname = "meetily"\n');
  // Windows takes another app for a new one if this changes, and Linux both for owners of one file
  expect(config.bundle.windows.wix.upgradeCode).toBe('293c4b6a-4aa1-5ef8-9cfd-823fc6139987');
  expect(config.bundle.linux.deb).toMatchObject({ conflicts: ['meetily'], replaces: ['meetily'] });
  expect(tauri('Info.plist')).toMatch(/<string>tandem<\/string>\s*<string>meetily<\/string>/);
  expect(tauri('src/api_keys/keychain.rs')).toContain('LABEL: &str = "Meetily API keys"');
  expect(tauri('src/notifications/settings.rs')).toContain('path.push("meetily")');
  expect(read('frontend/src/services/indexedDBService.ts')).toContain("'MeetilyRecoveryDB'");
  const stored = files.filter((file) => file.startsWith('frontend/src/')).flatMap((file) => read(file).match(/'meetily[._][\w.]+'/g) ?? []);
  expect([...new Set(stored)].sort()).toEqual(["'meetily.speakerOffer.closed'"]);
});
