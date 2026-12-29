import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from 'bun:test';
import { COHERE_LANGUAGES, cohereModelAbout, cohereModelName } from '../../src/lib/cohere';

const rust = (file: string) => readFileSync(join(import.meta.dir, '../../src-tauri/src/cohere_engine', file), 'utf8');

test('the languages are those of the engine', () => {
  const [, codes] = /LANGUAGES: \[&str; \d+\] = \[(.*)\]/.exec(rust('language.rs'))!;
  expect([...codes.matchAll(/"(\w+)"/g)].map(([, code]) => code)).toEqual(COHERE_LANGUAGES);
  expect(COHERE_LANGUAGES).not.toContain('ru');
});

test('every model of the catalog has a name, and says that it does not know all languages', () => {
  const models = [...rust('catalog.rs').matchAll(/ name: "([^"]+)",\s+title: "Cohere ([^"]+)"/g)];
  expect(models).toHaveLength(2);
  for (const [, name, title] of models) {
    expect(cohereModelName(name)).toBe(title);
    expect(cohereModelAbout(name)).toContain('14 languages, not Russian');
  }
});
