import { useSyncExternalStore } from 'react';
import { emit } from '@tauri-apps/api/event';

export type ThemeChoice = 'auto' | 'light' | 'dark';
export type Theme = 'light' | 'dark';

const KEY = 'theme';

/**
 * Runs before the first paint, in the head of the page. `auto` follows the system.
 * Without a choice too: that is how other programs of macOS begin.
 */
export const SET_THEME = `(function () {
  var choice = null;
  try { choice = localStorage.getItem('${KEY}'); } catch (e) {}
  var isLight = choice === 'light' || (choice !== 'dark' && matchMedia('(prefers-color-scheme: light)').matches);
  document.documentElement.classList.remove('light', 'dark');
  document.documentElement.classList.add(isLight ? 'light' : 'dark');
})()`;

const listeners = new Set<() => void>();
const system = () => (typeof window === 'undefined' || !window.matchMedia ? null : window.matchMedia('(prefers-color-scheme: light)'));

export function themeChoice(): ThemeChoice {
  const stored = typeof localStorage === 'undefined' ? null : localStorage.getItem(KEY);
  return stored === 'light' || stored === 'dark' ? stored : 'auto';
}

export function currentTheme(): Theme {
  const choice = themeChoice();
  if (choice !== 'auto') return choice;
  return system()?.matches ? 'light' : 'dark';
}

function paint() {
  const root = document.documentElement;
  const theme = currentTheme();
  if (!root.classList.contains(theme)) {
    root.classList.remove('light', 'dark');
    root.classList.add(theme);
  }
  listeners.forEach((listener) => listener());
}

/** The page, and the window around it: its buttons and what shines through it. */
async function apply() {
  const choice = themeChoice();
  if (choice !== 'auto') paint();
  try {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    await getCurrentWindow().setTheme(choice === 'auto' ? null : choice);
  } catch (error) {
    console.error('Failed to change the theme of the window:', error);
  }
  if (choice === 'auto') {
    // The page learns the theme of the system a moment after its window
    await new Promise((resolve) => setTimeout(resolve, 80));
    paint();
  }
}

export function chooseTheme(choice: ThemeChoice) {
  localStorage.setItem(KEY, choice);
  listeners.forEach((listener) => listener());
  void apply();
}

/** Call it once. Follows the system while the choice is `auto`. */
export function followTheme(): () => void {
  // The window waits for this before it appears, see src-tauri/src/lib.rs
  void apply().then(() => emit('theme-ready')).catch((error) => console.error('Failed to show the window:', error));
  const media = system();
  media?.addEventListener('change', paint);
  return () => media?.removeEventListener('change', paint);
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
};

export const useTheme = (): Theme => useSyncExternalStore(subscribe, currentTheme, () => 'dark');
export const useThemeChoice = (): ThemeChoice => useSyncExternalStore(subscribe, themeChoice, () => 'auto');
