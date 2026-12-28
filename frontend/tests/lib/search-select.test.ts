import { expect, test } from 'bun:test';
import { matchOption } from '../../src/components/SearchSelect';

test('finds options by words, not by scattered letters', () => {
  expect(matchOption('ru', 'rus', ['Russian'])).toBeGreaterThan(0);
  expect(matchOption('tr', 'rus', ['Turkish'])).toBe(0);
  expect(matchOption('anthropic/claude-sonnet-4.5', 'sonnet claude')).toBeGreaterThan(0);
  expect(matchOption('en', '', ['English'])).toBeGreaterThan(0);
});

test('an exact code comes first', () => {
  expect(matchOption('de', 'DE', ['German'])).toBeGreaterThan(matchOption('auto', 'DE', ['Auto Detect']));
});
