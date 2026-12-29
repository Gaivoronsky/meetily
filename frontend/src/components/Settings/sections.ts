import {
  AppWindow, AudioLines, Bot, Boxes, Ellipsis, Info, Keyboard, Mic, Palette, Sparkles, TextCursorInput, Volume2, type LucideIcon,
} from 'lucide-react';

export type SettingsSection =
  | 'appearance' | 'sound' | 'shortcuts' | 'application' | 'models'
  | 'recording' | 'transcription' | 'summary'
  | 'text-input' | 'agents' | 'claude' | 'other'
  | 'about';

export interface SectionItem {
  id: SettingsSection;
  label: string;
  /** Null: the character of the places where Claude works */
  icon: LucideIcon | null;
  /** Everything in it needs macOS */
  isMacOnly?: boolean;
}

/** The list at the left of the settings */
export const SECTION_GROUPS: Array<{ name?: string; items: SectionItem[] }> = [
  {
    items: [
      { id: 'appearance', label: 'Appearance', icon: Palette },
      { id: 'sound', label: 'Sound', icon: Volume2 },
      { id: 'shortcuts', label: 'Shortcuts', icon: Keyboard, isMacOnly: true },
      { id: 'application', label: 'Application', icon: AppWindow },
      { id: 'models', label: 'Models', icon: Boxes },
    ],
  },
  {
    name: 'Meetings',
    items: [
      { id: 'recording', label: 'Recording', icon: Mic },
      { id: 'transcription', label: 'Transcription', icon: AudioLines },
      { id: 'summary', label: 'Summary', icon: Sparkles },
    ],
  },
  {
    name: 'Advanced',
    items: [
      { id: 'text-input', label: 'Text input', icon: TextCursorInput, isMacOnly: true },
      { id: 'agents', label: 'Agents', icon: Bot, isMacOnly: true },
      { id: 'claude', label: 'Claude', icon: null },
      { id: 'other', label: 'Other', icon: Ellipsis },
    ],
  },
];
export const ABOUT_SECTION: SectionItem = { id: 'about', label: 'About Meetily', icon: Info };
export const ALL_SECTIONS = [...SECTION_GROUPS.flatMap(({ items }) => items), ABOUT_SECTION];
export const FIRST_SECTION = ALL_SECTIONS[0].id;

/** Sections of earlier versions, and where most of each is now */
const OLD_NAMES: Record<string, SettingsSection> = { general: 'application', dictation: 'shortcuts', beta: 'other' };

/** The section for a name that comes from elsewhere, such as an event of Rust. Always one that exists. */
export function sectionOf(name: string | null | undefined): SettingsSection {
  return ALL_SECTIONS.find(({ id }) => id === name)?.id ?? OLD_NAMES[name ?? ''] ?? FIRST_SECTION;
}
