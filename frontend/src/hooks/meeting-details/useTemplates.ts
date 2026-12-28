import { useState, useEffect, useCallback } from 'react';
import { invoke as invokeTauri } from '@tauri-apps/api/core';
import { useRecordingWindow } from '@/contexts/RecordingWindowContext';
import Analytics from '@/lib/analytics';

interface Template {
  id: string;
  name: string;
  description: string;
}

/** The templates and the selected one, which is the default template of the settings until another one is chosen. */
export function useTemplates() {
  const { settings, error } = useRecordingWindow();
  const [availableTemplates, setAvailableTemplates] = useState<Template[] | null>(null);
  /** Only for the open meeting: the default stays */
  const [chosenTemplate, setChosenTemplate] = useState<string | null>(null);

  // Fetch available templates on mount
  useEffect(() => {
    const fetchTemplates = async () => {
      try {
        const templates = await invokeTauri<Template[]>('api_list_templates');
        console.log('Available templates:', templates);
        setAvailableTemplates(templates);
      } catch (error) {
        console.error('Failed to fetch templates:', error);
        setAvailableTemplates([]);
      }
    };
    fetchTemplates();
  }, []);

  // A custom template can be deleted after it became the default
  const defaultTemplate = availableTemplates?.find(({ id }) => id === settings?.template)?.id ?? 'standard_meeting';

  // Handle template selection
  const handleTemplateSelection = useCallback((templateId: string, templateName: string) => {
    setChosenTemplate(templateId);
    Analytics.trackFeatureUsed('template_selected');
  }, []);

  return {
    availableTemplates: availableTemplates ?? [],
    selectedTemplate: chosenTemplate ?? defaultTemplate,
    handleTemplateSelection,
    /** The default template is not known yet */
    isLoading: availableTemplates === null || (!settings && !error),
  };
}
