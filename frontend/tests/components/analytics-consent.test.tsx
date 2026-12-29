import React, { useState } from 'react';
import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originals = await Promise.all([
  '@tauri-apps/api/core', '@tauri-apps/plugin-store', '../../src/lib/analytics', '../../src/components/AnalyticsDataModal', 'sonner', '../../src/contexts/SettingsContext', 'next/link',
].map(async (path) => [path, { ...await import(path) }] as const));
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });

/** Writing the choice waits for this */
let disk: Promise<void>;
let saved: boolean;
const disable = mock(async () => {});
const Modal = (_props: { isOpen: boolean; onClose: () => void; onConfirmDisable: () => void }) => null;
mock.module('@tauri-apps/api/core', () => ({ invoke: async () => null }));
mock.module('@tauri-apps/plugin-store', () => ({
  load: async () => ({
    set: async (key: string, value: boolean) => { if (key === 'analyticsOptedIn') saved = value; },
    save: () => disk,
  }),
}));
mock.module('../../src/lib/analytics', () => {
  const Analytics = { getPersistentUserId: async () => 'user_1', disable };
  return { Analytics, default: Analytics };
});
mock.module('../../src/components/AnalyticsDataModal', () => ({ default: Modal }));
mock.module('sonner', () => ({ toast: { error: () => {} } }));
const closeSettings = mock(() => {});
mock.module('../../src/contexts/SettingsContext', () => ({ useSettings: () => ({ closeSettings }) }));
mock.module('next/link', () => ({ default: (props: React.ComponentProps<'a'>) => <a {...props} /> }));
const { AnalyticsContext } = await import('../../src/components/AnalyticsProvider');
const { default: AnalyticsConsentSwitch } = await import('../../src/components/AnalyticsConsentSwitch');

function Page() {
  const [isAnalyticsOptedIn, setIsAnalyticsOptedIn] = useState(true);
  return (
    <AnalyticsContext.Provider value={{ isAnalyticsOptedIn, setIsAnalyticsOptedIn }}>
      <AnalyticsConsentSwitch />
    </AnalyticsContext.Provider>
  );
}

let view: ReactTestRenderer;
const control = () => view.root.findByProps({ id: 'usage-analytics', role: 'switch' }).props;
const turn = (enabled: boolean) => act(async () => { view.root.findByProps({ id: 'usage-analytics' }).props.onCheckedChange(enabled); });
beforeEach(async () => {
  disk = Promise.resolve();
  saved = true;
  disable.mockClear();
  await act(async () => { view = create(<Page />); });
});

test('analytics is turned off only after the question', async () => {
  await turn(false);
  expect(view.root.findByType(Modal).props.isOpen).toBe(true);
  expect(control()['aria-checked']).toBe(true);
  await act(async () => { view.root.findByType(Modal).props.onClose(); });
  expect(disable).not.toHaveBeenCalled();

  await turn(false);
  await act(async () => { view.root.findByType(Modal).props.onConfirmDisable(); });
  expect(control()['aria-checked']).toBe(false);
  expect(saved).toBe(false);
  expect(disable).toHaveBeenCalledTimes(1);
});

test('while the choice is saved the switch ignores clicks, but can take the focus back from the dialog', async () => {
  let finish = () => {};
  disk = new Promise((resolve) => { finish = resolve; });
  await turn(false);
  await act(async () => { view.root.findByType(Modal).props.onConfirmDisable(); });
  expect(control()['aria-disabled']).toBe(true);
  expect(control().disabled).toBeFalsy();
  await turn(true);
  await act(async () => { finish(); });
  expect(saved).toBe(false);
  expect(control()['aria-checked']).toBe(false);
});

test('the privacy policy opens in the help, without the settings in front of it', async () => {
  const link = view.root.findByType('a');
  expect(link.props.href).toBe('/feedback?topic=PRIVACY_POLICY');
  await act(async () => { link.props.onClick(); });
  expect(closeSettings).toHaveBeenCalledTimes(1);
});
