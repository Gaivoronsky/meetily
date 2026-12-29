import React from 'react';
import { afterAll, afterEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
const originals = await Promise.all(['@tauri-apps/api/core', '@tauri-apps/api/event', '../../src/lib/analytics', '../../src/components/ui/select'].map(async path =>
  [path, { ...await import(path) }] as const));
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });

let fail = false;
/** The list of devices waits for this */
let system: Promise<void> = Promise.resolve();
let devices: Array<{ name: string; device_type: string }> = [];
let preferred: string | null = null;
mock.module('@tauri-apps/api/core', () => ({ invoke: mock(async (command: string) => {
  if (command === 'get_preferred_microphone') return preferred;
  await system;
  if (fail) throw 'No sound server';
  return devices;
}) }));
mock.module('@tauri-apps/api/event', () => ({ listen: mock(async () => () => {}) }));
mock.module('../../src/lib/analytics', () => ({ default: { track: async () => {} } }));
mock.module('../../src/components/ui/select', () => ({
  Select: ({ children }: any) => <div>{children}</div>,
  SelectContent: ({ children }: any) => <div>{children}</div>,
  SelectItem: ({ children }: any) => <div>{children}</div>,
  SelectTrigger: ({ children }: any) => <div>{children}</div>,
  SelectValue: () => <span />,
}));
const { DeviceSelection } = await import('../../src/components/DeviceSelection');
const { DictationContext } = await import('../../src/contexts/DictationContext');
let renderer: ReactTestRenderer | undefined;
afterEach(async () => {
  if (renderer) await act(async () => renderer!.unmount());
  Reflect.deleteProperty(globalThis, 'window');
});
test('recording device settings render after loading without OS plugin internals', async () => {
  Object.defineProperty(globalThis, 'window', { configurable: true, value: {} });
  await act(async () => {
    renderer = create(<DeviceSelection selectedDevices={{ micDevice: null, systemDevice: null }} onDeviceChange={() => {}} />);
  });
  expect(JSON.stringify(renderer!.toJSON())).toContain('System audio');
});

test('unavailable saved selections remain selected without resetting preferences', async () => {
  Object.defineProperty(globalThis, 'window', { configurable: true, value: {} });
  const changed = mock(() => {});
  await act(async () => {
    renderer = create(<DeviceSelection selectedDevices={{ micDevice: 'Old Mic (input)', systemDevice: null }} onDeviceChange={changed} />);
  });
  expect(JSON.stringify(renderer!.toJSON())).toContain('Old Mic (input)');
  expect(JSON.stringify(renderer!.toJSON())).toContain('Not connected');
  expect(changed).not.toHaveBeenCalled();
});

test('a saved device is not reported as missing when the list could not be loaded', async () => {
  Object.defineProperty(globalThis, 'window', { configurable: true, value: {} });
  fail = true;
  await act(async () => {
    renderer = create(<DeviceSelection selectedDevices={{ micDevice: 'USB Mic', systemDevice: null }} onDeviceChange={() => {}} />);
  });
  fail = false;
  const text = JSON.stringify(renderer!.toJSON());
  expect(text).toContain('No sound server');
  expect(text).toContain('USB Mic');
  expect(text).not.toContain('Not connected');
});

test('while the list is loaded again, no device is reported as missing', async () => {
  Object.defineProperty(globalThis, 'window', { configurable: true, value: {} });
  fail = true;
  await act(async () => {
    renderer = create(<DeviceSelection selectedDevices={{ micDevice: 'USB Mic', systemDevice: null }} onDeviceChange={() => {}} />);
  });
  fail = false;
  let answer = () => {};
  system = new Promise((resolve) => { answer = resolve; });
  const retry = renderer!.root.findAll((node) => node.type === 'button' && node.props.children === 'Try again')[0];
  await act(async () => { retry.props.onClick(); });
  // The button stays, so it keeps the keyboard focus
  expect(JSON.stringify(renderer!.toJSON())).toContain('Try again');
  expect(JSON.stringify(renderer!.toJSON())).not.toContain('Not connected');
  await act(async () => { answer(); });
  expect(JSON.stringify(renderer!.toJSON())).toContain('Not connected. Choose another device.');
});

test('during a recording nobody is asked to choose a locked device', async () => {
  Object.defineProperty(globalThis, 'window', { configurable: true, value: {} });
  await act(async () => {
    renderer = create(<DeviceSelection disabled selectedDevices={{ micDevice: 'USB Mic', systemDevice: null }} onDeviceChange={() => {}} />);
  });
  const text = JSON.stringify(renderer!.toJSON());
  expect(text).toContain('Not connected.');
  expect(text).not.toContain('Choose another device');
});

test('a crossed out microphone is offered only if it is chosen, and the one with a star is named', async () => {
  Object.defineProperty(globalThis, 'window', { configurable: true, value: {} });
  devices = ['Mac', 'Headset', 'Camera'].map((name) => ({ name, device_type: 'Input' }));
  preferred = 'Headset';
  const dictation = { overview: { settings: { hidden_microphones: ['Camera', 'Mac'] } } } as unknown as React.ContextType<typeof DictationContext>;
  const show = async (micDevice: string | null) => {
    await act(async () => {
      renderer = create(
        <DictationContext.Provider value={dictation}>
          <DeviceSelection selectedDevices={{ micDevice, systemDevice: null }} onDeviceChange={() => {}} />
        </DictationContext.Provider>
      );
    });
    return JSON.stringify(renderer!.toJSON());
  };
  const automatic = await show(null);
  expect(automatic).toContain('Now Headset, as chosen in Settings > Dictation');
  expect(automatic).not.toContain('Camera');
  const chosen = await show('Camera');
  expect(chosen).toContain('Camera');
  expect(chosen).not.toContain('Mac"');
  expect(chosen).toContain('Your voice and the room');
  devices = [];
  preferred = null;
});
