import React, { useState, useEffect } from "react";
import { invoke } from '@tauri-apps/api/core';
import { getVersion } from '@tauri-apps/api/app';
import Image from 'next/image';
import { UpdateDialog } from "./UpdateDialog";
import { updateService, UpdateInfo, UPDATES_ENABLED } from '@/services/updateService';
import { SettingsGroup, SettingsRow } from '@/components/ui/settings-group';
import { Button } from './ui/button';
import { Loader2 } from 'lucide-react';
import { toast } from 'sonner';

const FEATURES = [
  { label: 'Private', text: 'Recorded and transcribed on this computer, unless you choose a company' },
  { label: 'Any model', text: 'Local, Claude or another provider' },
  { label: 'Any meeting', text: 'Google Meet, Zoom, Teams or in one room' },
];

const LINKS = [
  {
    label: 'Built by Zackriya Solutions',
    description: 'They also build private AI agents and products for companies.',
    url: 'https://meetily.zackriya.com/#about',
  },
  {
    label: 'Privacy policy',
    url: 'https://github.com/Zackriya-Solutions/meeting-minutes/blob/main/PRIVACY_POLICY.md',
  },
];

export function About() {
  const [currentVersion, setCurrentVersion] = useState<string | null>(null);
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [isChecking, setIsChecking] = useState(false);
  const [showUpdateDialog, setShowUpdateDialog] = useState(false);

  useEffect(() => {
    // Get current version on mount
    getVersion().then(setCurrentVersion).catch(console.error);
  }, []);

  const openLink = async (url: string) => {
    try {
      await invoke('open_external_url', { url });
    } catch (error) {
      console.error('Failed to open link:', error);
      toast.error('Could not open the link', { description: String(error) });
    }
  };

  const handleCheckForUpdates = async () => {
    setIsChecking(true);
    try {
      const info = await updateService.checkForUpdates(true);
      setUpdateInfo(info);
      if (info.available) {
        setShowUpdateDialog(true);
      } else {
        toast.success('You are running the latest version');
      }
    } catch (error: any) {
      console.error('Failed to check for updates:', error);
      toast.error('Failed to check for updates: ' + (error.message || 'Unknown error'));
    } finally {
      setIsChecking(false);
    }
  };

  return (
    <div className="space-y-5">
      <div className="flex items-center gap-2.5">
        <Image src="/icon_128x128.png" alt="" width={64} height={64} className="-ml-1.5" />
        <div className="min-w-0 flex-1">
          <h3 className="text-lg font-semibold">Meetily</h3>
          {currentVersion && <p className="selectable text-xs text-ink-muted">Version {currentVersion}</p>}
          <p className="mt-1 text-sm">Records meetings, writes down what was said and summarizes it.</p>
        </div>
        {UPDATES_ENABLED && (
          <Button variant="outline" onClick={handleCheckForUpdates} disabled={isChecking}>
            {isChecking && <Loader2 className="animate-spin" />}
            {isChecking ? 'Checking...' : 'Check for Updates'}
          </Button>
        )}
      </div>

      <SettingsGroup title="What makes Meetily different">
        {FEATURES.map(({ label, text }) => (
          <SettingsRow key={label} label={label}>
            <span className="text-sm text-ink-muted">{text}</span>
          </SettingsRow>
        ))}
      </SettingsGroup>

      <SettingsGroup>
        {LINKS.map(({ label, description, url }) => (
          <SettingsRow key={url} label={label} description={description}>
            <Button variant="outline" aria-label={`Open the website: ${label}`} onClick={() => openLink(url)}>Open</Button>
          </SettingsRow>
        ))}
      </SettingsGroup>

      <UpdateDialog
        open={showUpdateDialog}
        onOpenChange={setShowUpdateDialog}
        updateInfo={updateInfo}
      />
    </div>
  );
}
