import { afterAll, describe, expect, mock, test } from 'bun:test';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';

const originals = await Promise.all([
  '@tauri-apps/plugin-updater',
  '@tauri-apps/plugin-process',
  '@tauri-apps/api/app',
  '../../src/contexts/SettingsContext',
].map(async (path) => [path, { ...await import(path) }] as const));
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });

// The official server always has a "newer" version for this fork.
const check = mock(async () => ({ available: true, version: '99.0.0' }));
mock.module('@tauri-apps/plugin-updater', () => ({ check }));
mock.module('@tauri-apps/plugin-process', () => ({ relaunch: mock(async () => {}) }));
mock.module('@tauri-apps/api/app', () => ({ getVersion: async () => '0.5.0' }));
mock.module('../../src/contexts/SettingsContext', () => ({ useSettings: () => ({ closeSettings() {} }) }));

const { UpdateService } = await import('../../src/services/updateService');
const { About } = await import('../../src/components/About');
const config = await Bun.file(
  new URL('../../src-tauri/tauri.conf.json', import.meta.url)
).json();

// Official builds do not include TinyASR, so installing one would remove it.
describe('updates to official Meetily builds are disabled', () => {
  test('neither automatic nor manual checks contact the update server', async () => {
    const service = new UpdateService();
    for (const force of [false, true]) {
      expect(await service.checkForUpdates(force)).toEqual({
        available: false,
        currentVersion: '0.5.0',
      });
    }
    expect(check).not.toHaveBeenCalled();
  });

  test('the About window does not offer to check for updates', () => {
    const html = renderToStaticMarkup(createElement(About));
    expect(html).toContain('What makes Tandem different');
    expect(html).not.toContain('Check for Updates');
    // Whose work it is made from, and the policy of this version instead of theirs
    expect(html).toContain('A fork of Meetily');
    expect(html).toContain('href="/feedback?topic=PRIVACY_POLICY"');
  });

  test('the app has no update server and no permission to update itself', () => {
    expect(config.plugins.updater.endpoints).toEqual([]);
    expect(JSON.stringify(config.app.security.capabilities)).not.toContain('updater:');
    expect(config.bundle.createUpdaterArtifacts).toBeFalse();
  });
});
