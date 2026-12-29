import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { AppWindow } from 'lucide-react';
import { cn } from '@/lib/utils';

const icons = new Map<string, Promise<string | null>>();

function load(id: string): Promise<string | null> {
  let icon = icons.get(id);
  if (!icon) {
    icon = invoke<string | null>('get_program_icon', { id }).catch((error) => {
      console.error('Failed to load the icon of a program:', error);
      return null;
    });
    icons.set(id, icon);
  }
  return icon;
}

interface ProgramIconProps {
  id: string | null;
  className?: string;
  /** Instead of the plain window for a program that is not installed */
  fallback?: React.ReactNode;
}

/** The icon of an installed program by its bundle identifier. */
export function ProgramIcon({ id, className, fallback }: ProgramIconProps) {
  const [icon, setIcon] = useState<string | null>(null);
  useEffect(() => {
    let isCurrent = true;
    setIcon(null);
    if (id) void load(id).then((next) => { if (isCurrent) setIcon(next); });
    return () => { isCurrent = false; };
  }, [id]);

  const size = cn('size-3.5 shrink-0', className);
  return icon
    ? <img src={`data:image/png;base64,${icon}`} alt="" className={size} />
    : fallback ?? <AppWindow aria-hidden="true" className={cn(size, 'text-ink-faint')} />;
}
