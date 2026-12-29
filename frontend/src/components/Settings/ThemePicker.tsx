import React from 'react';
import { chooseTheme, useThemeChoice, type Theme, type ThemeChoice } from '@/lib/theme';
import { cn } from '@/lib/utils';

/** A window with two lines of text, in the colors of the theme */
function Picture({ theme, className }: { theme: Theme; className?: string }) {
  const isLight = theme === 'light';
  return (
    <span className={cn('flex h-full flex-1 items-end overflow-hidden', className)} style={{ background: isLight ? '#b9c7d8' : '#34404f' }}>
      <span className="flex h-[26px] w-full flex-col gap-1 rounded-t-[5px] p-1.5" style={{ background: isLight ? '#fafaf9' : '#1b1a18', marginInline: 5 }}>
        <span className="h-1 w-3/4 rounded-full" style={{ background: isLight ? 'rgba(0,0,0,.6)' : 'rgba(255,255,255,.75)' }} />
        <span className="h-1 w-1/2 rounded-full" style={{ background: isLight ? 'rgba(0,0,0,.25)' : 'rgba(255,255,255,.3)' }} />
      </span>
    </span>
  );
}

const THEMES: Array<{ id: ThemeChoice; name: string; picture: React.ReactNode }> = [
  { id: 'auto', name: 'Auto', picture: <><Picture theme="dark" /><Picture theme="light" /></> },
  { id: 'light', name: 'Light', picture: <Picture theme="light" /> },
  { id: 'dark', name: 'Dark', picture: <Picture theme="dark" /> },
];

export function ThemePicker() {
  const value = useThemeChoice();
  return (
    <div role="radiogroup" aria-label="Theme" className="flex gap-4">
      {THEMES.map(({ id, name, picture }) => (
        <label key={id} className={cn('relative text-center text-ctl', value === id ? 'font-medium text-ink' : 'text-ink-muted hover:text-ink')}>
          <input type="radio" name="theme" value={id} checked={value === id} onChange={() => chooseTheme(id)} className="peer sr-only" />
          <span className={cn(
            'mb-1.5 flex h-[46px] w-[72px] overflow-hidden rounded-lg transition-shadow duration-150 ease-out peer-focus-visible:outline peer-focus-visible:outline-2 peer-focus-visible:outline-offset-4 peer-focus-visible:outline-ring',
            value === id ? 'ring-2 ring-brand-bright' : 'ring-1 ring-line-strong',
          )}
          >
            {picture}
          </span>
          {name}
        </label>
      ))}
    </div>
  );
}
