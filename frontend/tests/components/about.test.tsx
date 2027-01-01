import { afterAll, expect, mock, test } from 'bun:test';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';

const original = { ...await import('../../src/contexts/SettingsContext') };
afterAll(() => { mock.module('../../src/contexts/SettingsContext', () => original); });
mock.module('../../src/contexts/SettingsContext', () => ({ useSettings: () => ({ closeSettings() {} }) }));
const { About } = await import('../../src/components/About');

test('About says whose work Tandem is made from, and has the policy of this version', () => {
  const html = renderToStaticMarkup(createElement(About));
  expect(html).toContain('What makes Tandem different');
  expect(html).toContain('Made from Meetily');
  expect(html).toContain('href="/feedback?topic=PRIVACY_POLICY"');
});
