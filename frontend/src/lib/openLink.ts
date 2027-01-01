import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { errorText } from '@/lib/utils';

/** In the browser */
export const openLink = (url: string) =>
  invoke('open_external_url', { url }).catch((error) => { toast.error('Could not open the link', { description: errorText(error), duration: 10_000 }); });

export const openOllamaDownload = () => { void openLink('https://ollama.com/download'); };
