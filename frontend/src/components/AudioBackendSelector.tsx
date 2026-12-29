import React, { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { ChevronRight } from 'lucide-react';
import { toast } from 'sonner';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { SettingsGroup, SettingsRow } from '@/components/ui/settings-group';

export interface BackendInfo {
  id: string;
  name: string;
  description: string;
}

/** How the sound of the system is captured. Only macOS has a choice, elsewhere nothing is shown. */
export function AudioBackendSelector({ disabled = false }: { disabled?: boolean }) {
  const [backends, setBackends] = useState<BackendInfo[]>([]);
  const [currentBackend, setCurrentBackend] = useState<string>('coreaudio');

  // Load available backends and current selection
  useEffect(() => {
    const loadBackends = async () => {
      try {
        // Get backend info (includes name and description)
        const backendInfo = await invoke<BackendInfo[]>('get_audio_backend_info');
        const current = await invoke<string>('get_current_audio_backend');
        setBackends(backendInfo);
        setCurrentBackend(current);
      } catch (err) {
        console.error('Failed to load audio backends:', err);
      }
    };

    loadBackends();
  }, []);

  // Handle backend selection
  const handleBackendChange = async (backendId: string) => {
    try {
      await invoke('set_audio_backend', { backend: backendId });
      setCurrentBackend(backendId);
    } catch (err) {
      console.error('Failed to set audio backend:', err);
      toast.error('Could not change the capture method', { description: String(err) });
    }
  };

  // Only show selector if there are multiple backends
  if (backends.length <= 1) return null;

  return (
    <details
      className="group scroll-mb-6"
      // It is the last thing on the page, so its content would open below the visible part
      onToggle={(event) => { if (event.currentTarget.open) event.currentTarget.scrollIntoView({ block: 'nearest' }); }}
    >
      <summary className="-ml-1 flex w-fit list-none items-center gap-1 rounded-sm text-sm font-medium text-ink-muted hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-details-marker]:hidden">
        <ChevronRight className="size-3.5 transition-transform group-open:rotate-90" />
        Advanced
      </summary>
      <SettingsGroup className="mt-2 duration-150 group-open:animate-in group-open:fade-in" footer="Applies to new recordings. The microphone is not affected.">
        <SettingsRow
          htmlFor="capture-backend"
          label="Capture of system audio"
          description={backends.find(({ id }) => id === currentBackend)?.description}
        >
          <Select value={currentBackend} onValueChange={handleBackendChange} disabled={disabled}>
            <SelectTrigger id="capture-backend" className="w-44">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {backends.map(({ id, name }) => (
                // ScreenCaptureKit cannot be chosen yet
                <SelectItem key={id} value={id} disabled={id === 'screencapturekit'}>{name}</SelectItem>
              ))}
            </SelectContent>
          </Select>
        </SettingsRow>
      </SettingsGroup>
    </details>
  );
}
