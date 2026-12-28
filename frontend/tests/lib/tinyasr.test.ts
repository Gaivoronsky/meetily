import { describe, expect, test } from 'bun:test';

import {
  filterModels,
  languageOptionsForModel,
  supportsLanguage,
  tinyAsrLanguageOptions,
  type TinyAsrModelInfo,
} from '../../src/lib/tinyasr';

const model = (
  name: string,
  title: string,
  languages: string[],
  status: TinyAsrModelInfo['status'] = 'Missing'
): TinyAsrModelInfo => ({ name, title, languages, status, size_mb: 32 });

describe('TinyASR languages', () => {
  test('offers automatic detection and the languages of the pack, without translation', () => {
    expect(tinyAsrLanguageOptions(['en', 'ru', 'uk'])).toEqual([
      { code: 'auto', name: 'Auto Detect (Original Language)' },
      { code: 'en', name: 'English' },
      { code: 'ru', name: 'Russian' },
      { code: 'uk', name: 'Ukrainian' },
    ]);
  });

  test('keeps the full language list for other engines', () => {
    const all = [{ code: 'auto', name: 'Auto' }, { code: 'auto-translate', name: 'Translate' }];
    expect(languageOptionsForModel({ provider: 'whisper' }, all)).toBe(all);
    expect(languageOptionsForModel(undefined, all)).toBe(all);
    expect(
      languageOptionsForModel({ provider: 'tinyasr', languages: ['fa'] }, all).map(({ code }) => code)
    ).toEqual(['auto', 'fa']);
  });

  test('knows which preferences a pack can serve', () => {
    expect(supportsLanguage(['en', 'ru'], 'ru')).toBeTrue();
    expect(supportsLanguage(['en', 'ru'], 'auto')).toBeTrue();
    expect(supportsLanguage(['en', 'ru'], 'auto-translate')).toBeTrue();
    expect(supportsLanguage(['en', 'ru'], 'de')).toBeFalse();
  });
});

describe('TinyASR model list', () => {
  const models = [
    model('en-ru-uk', 'English, Russian, Ukrainian', ['en', 'ru', 'uk']),
    model('fr-de', 'French, German', ['fr', 'de'], 'Available'),
    model('ja', 'Japanese', ['ja'], { Downloading: { progress: 10 } }),
  ];
  const names = (query: string) => filterModels(models, query).map(({ name }) => name);

  test('lists downloaded and downloading packs first', () => {
    expect(names('')).toEqual(['fr-de', 'ja', 'en-ru-uk']);
  });

  test('finds packs by language name or code', () => {
    expect(names(' russ ')).toEqual(['en-ru-uk']);
    expect(names('DE')).toEqual(['fr-de']);
    expect(names('klingon')).toEqual([]);
  });
});
