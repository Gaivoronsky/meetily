import { useState, useCallback } from 'react';
import { useRecordingWindow } from '@/contexts/RecordingWindowContext';
import { useTemplateList } from '@/hooks/useTemplateList';

/** Tandem had this template until there were tasks. Somebody can still have chosen it, and can have a file of their own for it */
const GONE = 'action_items';
const STANDARD = 'standard_meeting';

/**
 * The templates and the selected one, which is the default template of the settings until another one is chosen.
 * `preferred` comes before the default, if it still exists.
 */
export function useTemplates(preferred: string | null = null) {
  const { settings, error } = useRecordingWindow();
  const availableTemplates = useTemplateList();
  /** Only for the open meeting: the default stays */
  const [chosenTemplate, setChosenTemplate] = useState<string | null>(null);

  // A custom template can be deleted after it was chosen or became the default
  const existing = (wanted: string | null | undefined) => (
    availableTemplates?.find(({ id }) => id === wanted)?.id ?? (wanted === GONE ? STANDARD : undefined)
  );
  const defaultTemplate = existing(preferred) ?? existing(settings?.template) ?? STANDARD;

  // Handle template selection
  const handleTemplateSelection = useCallback((templateId: string, templateName: string) => {
    setChosenTemplate(templateId);
  }, []);

  return {
    availableTemplates: availableTemplates ?? [],
    selectedTemplate: existing(chosenTemplate) ?? defaultTemplate,
    handleTemplateSelection,
    /** The default template is not known yet */
    isLoading: availableTemplates === null || (!settings && !error),
  };
}
