import React from 'react';
import { afterEach, beforeEach, expect, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { Tabs, TabsList, TabsTrigger } from '../../src/components/ui/tabs';

const globals = ['MutationObserver', 'ResizeObserver'] as const;
const originals = globals.map((name) => Object.getOwnPropertyDescriptor(globalThis, name));
/** What the browser calls when something has changed */
let looks: Array<() => void>;
/** What it is asked to look at */
let observed: unknown[];
let tab: { offsetLeft: number; offsetWidth: number } | null;
let view: ReactTestRenderer;

beforeEach(() => {
  looks = [];
  observed = [];
  globals.forEach((name) => Object.defineProperty(globalThis, name, {
    configurable: true, value: class { constructor(look: () => void) { looks.push(look); } observe(_: unknown, options?: unknown) { observed.push(options); } disconnect() { looks = []; } },
  }));
});
afterEach(() => {
  act(() => { view.unmount(); });
  expect(looks).toEqual([]);
  globals.forEach((name, index) => {
    const original = originals[index];
    if (original) Object.defineProperty(globalThis, name, original); else Reflect.deleteProperty(globalThis, name);
  });
});

test('the background of the chosen tab slides, but not when it appears', () => {
  const list = { querySelector: () => tab };
  tab = { offsetLeft: 1, offsetWidth: 40 };
  act(() => {
    view = create(
      <Tabs value="a"><TabsList><TabsTrigger value="a">A</TabsTrigger><TabsTrigger value="b">B</TabsTrigger></TabsList></Tabs>,
      { createNodeMock: ({ type }) => (type === 'span' ? { parentElement: list } : null) },
    );
  });
  const background = () => {
    const { style, className } = view.root.findByType('span').props;
    return { ...style, slides: className.includes('transition-[left,width]') };
  };
  const look = (next: typeof tab) => { tab = next; act(() => { looks[0](); }); };
  expect(background()).toEqual({ left: 1, width: 40, slides: false });
  // A tab can also be added, moved or named again
  expect(observed[0]).toEqual({ subtree: true, childList: true, characterData: true, attributeFilter: ['data-state'] });
  look({ offsetLeft: 41, offsetWidth: 60 });
  expect(background()).toEqual({ left: 41, width: 60, slides: true });
  // Hidden, for example by another tab, and there again
  look({ offsetLeft: 0, offsetWidth: 0 });
  look({ offsetLeft: 1, offsetWidth: 40 });
  expect(background()).toEqual({ left: 1, width: 40, slides: false });
  look(null);
  expect(background().width).toBe(0);
});
