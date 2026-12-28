import React from 'react';
import { AudioLines, Mail, MessageCircle, NotebookPen, SlidersHorizontal, WandSparkles, type LucideIcon } from 'lucide-react';
import type { Preset } from '@/lib/dictation';
import { cn } from '@/lib/utils';

const ICONS: Record<Preset, LucideIcon> = {
  voice_to_text: AudioLines, message: MessageCircle, mail: Mail, note: NotebookPen, super: WandSparkles, custom: SlidersHorizontal,
};

export function PresetIcon({ preset, className }: { preset: Preset; className?: string }) {
  const Icon = ICONS[preset];
  return <Icon aria-hidden="true" className={cn('size-4 shrink-0 text-ink-muted', className)} />;
}
