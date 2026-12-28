import React from 'react';
import {
  AudioLines, BookOpen, Briefcase, Bug, Calendar, Code, Feather, Globe, GraduationCap, Heart, Languages, ListChecks, Mail, MessageCircle, Mic,
  Music, NotebookPen, Palette, Rocket, ShoppingCart, SlidersHorizontal, Terminal, Users, WandSparkles, type LucideIcon,
} from 'lucide-react';
import type { DictationMode, Preset } from '@/lib/dictation';
import { cn } from '@/lib/utils';

const ICONS: Record<Preset, LucideIcon> = {
  voice_to_text: AudioLines, message: MessageCircle, mail: Mail, note: NotebookPen, super: WandSparkles, custom: SlidersHorizontal,
};

/** What a mode can have instead of the icon of its preset. The names are stored. */
export const MODE_ICONS: Record<string, LucideIcon> = {
  mic: Mic, message: MessageCircle, mail: Mail, note: NotebookPen, feather: Feather, list: ListChecks, code: Code, terminal: Terminal, bug: Bug,
  globe: Globe, languages: Languages, briefcase: Briefcase, users: Users, calendar: Calendar, book: BookOpen, study: GraduationCap,
  palette: Palette, music: Music, rocket: Rocket, cart: ShoppingCart, heart: Heart,
};

export function PresetIcon({ preset, className }: { preset: Preset; className?: string }) {
  const Icon = ICONS[preset];
  return <Icon aria-hidden="true" className={cn('size-4 shrink-0 text-ink-muted', className)} />;
}

export function ModeIcon({ mode, className }: { mode: Pick<DictationMode, 'preset' | 'icon'>; className?: string }) {
  const Icon = (mode.icon && MODE_ICONS[mode.icon]) || ICONS[mode.preset];
  return <Icon aria-hidden="true" className={cn('size-4 shrink-0 text-ink-muted', className)} />;
}
