import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { SettingsError, SettingsRow } from '@/components/ui/settings-group';
import { useRecordingWindow } from '@/contexts/RecordingWindowContext';
import { useTemplates } from '@/hooks/meeting-details/useTemplates';

/** The template that new summaries start with. The recording window changes the same setting. */
export function SummaryTemplateSettings() {
  const { settings, error, reload, change } = useRecordingWindow();
  const { availableTemplates, selectedTemplate, isLoading } = useTemplates();

  if (!settings && error) {
    return <SettingsError message="Could not load the default template" error={error} onRetry={reload} />;
  }

  const isMissing = !isLoading && availableTemplates.length === 0;
  return (
    <SettingsRow
      htmlFor="summary-template"
      label="Template"
      description={isMissing
        ? <span className="text-warn-ink">The templates could not be loaded. Open the settings again to retry.</span>
        : 'For new summaries. A meeting can use another one.'}
    >
      <Select
        value={isLoading ? '' : selectedTemplate}
        onValueChange={(template) => change({ template })}
        disabled={isLoading || isMissing}
      >
        <SelectTrigger id="summary-template" aria-describedby="summary-template-about" className="w-56"><SelectValue /></SelectTrigger>
        <SelectContent>
          {availableTemplates.map(({ id, name }) => <SelectItem key={id} value={id}>{name}</SelectItem>)}
        </SelectContent>
      </Select>
    </SettingsRow>
  );
}
