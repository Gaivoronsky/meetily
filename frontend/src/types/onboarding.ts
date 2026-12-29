import type { LucideIcon } from 'lucide-react';

export type OnboardingStep = 1 | 2 | 3 | 4 | 5;

export type PermissionStatus = 'checking' | 'not_determined' | 'authorized' | 'denied';

export interface OnboardingPermissions {
  microphone: PermissionStatus;
  systemAudio: PermissionStatus;
  screenRecording: PermissionStatus;
}

export interface OnboardingContainerProps {
  step: OnboardingStep;
  /** Above the title */
  picture?: React.ReactNode;
  title: string;
  description: React.ReactNode;
  children: React.ReactNode;
  /** The main button and what is under it */
  footer: React.ReactNode;
}

export interface PermissionRowProps {
  icon: LucideIcon;
  title: string;
  description: string;
  status: PermissionStatus;
  /** The system is asking for this permission */
  isPending: boolean;
  disabled: boolean;
  onAction: () => void;
}
