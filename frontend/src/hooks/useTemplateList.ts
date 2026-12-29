import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { TemplateInfo } from '@/lib/summaryTemplates';

const CHANGED = 'summary-templates-changed';

/** The settings open over a page that shows the templates too. */
export const tellTemplatesChanged = () => window.dispatchEvent(new Event(CHANGED));

/** The templates of summaries. Null until they are loaded, and empty if that has failed. */
export function useTemplateList(): TemplateInfo[] | null {
  const [templates, setTemplates] = useState<TemplateInfo[] | null>(null);

  useEffect(() => {
    let isCurrent = true;
    const load = async () => {
      let loaded: TemplateInfo[] = [];
      try {
        loaded = await invoke<TemplateInfo[]>('api_list_templates');
      } catch (error) {
        console.error('Failed to load the templates:', error);
      }
      if (isCurrent) setTemplates(loaded);
    };
    void load();
    window.addEventListener(CHANGED, load);
    return () => {
      isCurrent = false;
      window.removeEventListener(CHANGED, load);
    };
  }, []);

  return templates;
}
