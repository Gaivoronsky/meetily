import { describe, expect, test } from 'bun:test';

import { createElement } from 'react';
import { act, create } from 'react-test-renderer';

import { TinyAsrLanguagePicker } from '../../src/components/TinyAsrLanguagePicker';
import {
  filterModels,
  languageForModel,
  languageOptionsForModel,
  languagePreferenceName,
  supportsLanguage,
  tinyAsrLanguageOptions,
  toggleLanguage,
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
      { code: 'auto', name: 'Auto-detect' },
      { code: 'en', name: 'English' },
      { code: 'ru', name: 'Russian' },
      { code: 'uk', name: 'Ukrainian' },
    ]);
  });

  test('keeps the full language list for other engines', () => {
    const all = [{ code: 'auto', name: 'Auto' }, { code: 'auto-translate', name: 'Translate' }];
    expect(languageOptionsForModel({ provider: 'whisper' }, all)).toBe(all);
    expect(languageOptionsForModel(undefined, all)).toBe(all);
    // A company is not asked to translate
    expect(languageOptionsForModel({ provider: 'company' }, all)).toEqual([all[0]]);
    expect(
      languageOptionsForModel({ provider: 'tinyasr', languages: ['fa'] }, all).map(({ code }) => code)
    ).toEqual(['auto', 'fa']);
    const cohere = languageOptionsForModel({ provider: 'cohere' }, all).map(({ code }) => code);
    expect(cohere).toHaveLength(15);
    expect(cohere).not.toContain('auto-translate');
  });

  test('knows which preferences a pack can serve', () => {
    expect(supportsLanguage(['en', 'ru'], 'ru')).toBeTrue();
    expect(supportsLanguage(['en', 'ru'], 'auto')).toBeTrue();
    expect(supportsLanguage(['en', 'ru'], 'auto-translate')).toBeTrue();
    expect(supportsLanguage(['en', 'ru'], 'de')).toBeFalse();
    expect(supportsLanguage(['en', 'ru', 'uk'], 'ru,en')).toBeTrue();
    expect(supportsLanguage(['en', 'ru', 'uk'], 'ru,de')).toBeFalse();
  });

  test('selects several languages and returns to automatic detection without any', () => {
    expect(toggleLanguage('auto', 'ru')).toBe('ru');
    expect(toggleLanguage('auto-translate', 'ru')).toBe('ru');
    expect(toggleLanguage('ru', 'en')).toBe('ru,en');
    expect(toggleLanguage('ru,en', 'ru')).toBe('en');
    expect(toggleLanguage('en', 'en')).toBe('auto');
  });

  test('names the selected languages', () => {
    const options = tinyAsrLanguageOptions(['en', 'ru', 'uk']);
    expect(languagePreferenceName('ru,en', options)).toBe('Russian, English');
    expect(languagePreferenceName('auto', options)).toBe('Auto-detect');
  });

  test('gives every engine a language it can use', () => {
    const tinyasr = { provider: 'tinyasr', languages: ['en', 'ru', 'uk'] };
    expect(languageForModel('ru,en', tinyasr)).toBe('ru,en');
    expect(languageForModel('ru,de', tinyasr)).toBe('auto');
    expect(languageForModel('auto-translate', tinyasr)).toBe('auto');
    expect(languageForModel('ru,en', { provider: 'whisper' })).toBe('auto');
    expect(languageForModel('mk', { provider: 'whisper' })).toBe('mk');
    expect(languageForModel('auto-translate', { provider: 'whisper' })).toBe('auto-translate');
    expect(languageForModel('auto-translate', { provider: 'company' })).toBe('auto');
    expect(languageForModel('ru', { provider: 'company' })).toBe('ru');
    expect(languageForModel('ru', { provider: 'parakeet' })).toBe('auto');
    expect(languageForModel('ru,en', undefined)).toBe('ru,en');
    const cohere = { provider: 'cohere' };
    expect(['de', 'ru', 'de,en', 'auto-translate', 'auto'].map((code) => languageForModel(code, cohere))).toEqual(['de', 'auto', 'auto', 'auto', 'auto']);
  });

  test('the picker shows the selection and changes it', () => {
    const changes: string[] = [];
    const picker = (value: string) => createElement(TinyAsrLanguagePicker, {
      value,
      onChange: (next: string) => changes.push(next),
      options: tinyAsrLanguageOptions(['en', 'ru', 'uk']),
    });
    let view!: ReturnType<typeof create>;
    act(() => { view = create(picker('auto')); });
    const boxes = () => view.root.findAllByType('input');
    expect(boxes().map((box) => box.props.checked)).toEqual([true, false, false, false]);
    act(() => boxes()[2].props.onChange());

    act(() => view.update(picker('ru')));
    act(() => boxes()[1].props.onChange());
    act(() => view.update(picker('ru,en')));
    expect(boxes().map((box) => box.props.checked)).toEqual([false, true, true, false]);
    act(() => boxes()[0].props.onChange());
    expect(changes).toEqual(['ru', 'ru,en', 'auto']);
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
