import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { AUDIO_EXTENSIONS, getAudioFormatsDisplayList } from '../../src/constants/audioFormats';

const read = (path: string) => readFileSync(new URL(`../../src-tauri/${path}`, import.meta.url), 'utf8');

test('Rust, the interface and the Finder know the same files', () => {
  const rust = read('src/audio/constants.rs').split('AUDIO_EXTENSIONS')[1].match(/"\w+"/g)!.map((name) => name.slice(1, -1));
  const [finder] = JSON.parse(read('tauri.macos.conf.json')).bundle.fileAssociations;
  expect(rust).toEqual([...AUDIO_EXTENSIONS]);
  expect([...finder.ext].sort()).toEqual([...AUDIO_EXTENSIONS].sort());
  for (const format of ['MOV', 'OPUS', 'WebM']) expect(getAudioFormatsDisplayList()).toContain(format);
});
