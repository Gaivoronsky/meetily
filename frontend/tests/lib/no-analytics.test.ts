import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from 'bun:test';

const root = join(import.meta.dir, '../../..');
/** The code of the app, what it is built from, and where its page may connect to */
const PLACES = [
  'frontend/src/**/*.{ts,tsx,js}', 'frontend/*.{js,mjs}', 'frontend/src-tauri/{src,build}/**/*.{rs,js}', 'frontend/src-tauri/build.rs', 'frontend/src-tauri/recording-window/*.swift',
  'llama-helper/src/**/*.rs', 'llama-helper/Cargo.toml', 'frontend/src-tauri/Cargo.toml', 'Cargo.{toml,lock}', 'frontend/package.json', 'frontend/src-tauri/tauri*.json',
];
const files = PLACES.flatMap((place) => [...new Bun.Glob(place).scanSync({ cwd: root })]);

/** Services that count what people do, and the beginning of a key of PostHog */
const SERVICES = /posthog|\bphc_|mixpanel|amplitude(?:\.com|-js|\/analytics)|@segment\/|segment\.(?:io|com)|\bsentry\b|bugsnag|datadog|aptabase|countly|matomo|plausible\.io|googletagmanager|firebase|telemetrydeck/i;
/** It deletes the file of an earlier version */
const KNOWS_THE_WORD = 'frontend/src-tauri/src/settings_files.rs';

/** The privacy policy says so */
test('the app has no analytics', () => {
  for (const file of ['Cargo.lock', 'frontend/src-tauri/Cargo.toml', 'frontend/package.json', 'frontend/src-tauri/tauri.conf.json', 'frontend/src/app/layout.tsx', 'frontend/next.config.js', 'frontend/src-tauri/build.rs', KNOWS_THE_WORD]) expect(files).toContain(file);
  const found = files.flatMap((file) => readFileSync(join(root, file), 'utf8').split('\n')
    .filter((line) => SERVICES.test(line) || (file !== KNOWS_THE_WORD && /analytics/i.test(line)))
    .map((line) => `${file}: ${line.trim().slice(0, 160)}`));
  expect(found).toEqual([]);
});

/** The tests of Rust cover what it does, but they have no running app */
test('the file of earlier versions is deleted at the start', () => {
  const start = /^pub fn start\([\s\S]*?^\}/m.exec(readFileSync(join(root, KNOWS_THE_WORD), 'utf8'))![0];
  expect(start).toContain('remove_analytics(&data_dir)');
  expect(readFileSync(join(root, 'frontend/src-tauri/src/lib.rs'), 'utf8')).toContain('settings_files::start(_app.handle());');
});
