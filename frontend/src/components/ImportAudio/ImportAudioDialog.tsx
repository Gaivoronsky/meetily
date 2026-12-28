import React, { useState, useEffect, useCallback, useMemo, useRef } from 'react';
import { ChevronDown, FileAudio, Loader2 } from 'lucide-react';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '../ui/dialog';
import { Button } from '../ui/button';
import { IconTile } from '../ui/icon-tile';
import { Input } from '../ui/input';
import { SettingsGroup, SettingsRow } from '../ui/settings-group';
import { toast } from 'sonner';
import { useConfig } from '@/contexts/ConfigContext';
import { useImportAudio, ImportResult } from '@/hooks/useImportAudio';
import { useRouter } from 'next/navigation';
import { useSidebar } from '../Sidebar/SidebarProvider';
import { JobError, JobProgress } from '../shared/JobState';
import { LanguageRow, ModelRow } from '../shared/TranscriptionOptions';
import { getAudioFormatsDisplayList } from '@/constants/audioFormats';
import { languageForModel } from '@/lib/tinyasr';
import { formatDuration } from '@/lib/time';
import { cn } from '@/lib/utils';
import { useTranscriptionModels, ModelOption } from '@/hooks/useTranscriptionModels';

interface ImportAudioDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** An object, so that the same file dropped again is a new request */
  preselectedFile?: { path: string } | null;
  onComplete?: () => void;
}

function formatFileSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GB`;
}

export function ImportAudioDialog({
  open,
  onOpenChange,
  preselectedFile,
  onComplete,
}: ImportAudioDialogProps) {
  const router = useRouter();
  const { refetchMeetings } = useSidebar();
  const { selectedLanguage, transcriptModelConfig } = useConfig();

  const [title, setTitle] = useState('');
  const [selectedLang, setSelectedLang] = useState(selectedLanguage || 'auto');
  const [showAdvanced, setShowAdvanced] = useState(false);
  const [titleModifiedByUser, setTitleModifiedByUser] = useState(false);

  // Always start as false — represents "dialog has not yet been opened".
  // Do NOT initialize from the `open` prop: if the component mounts with open=true
  // (e.g. drag-drop path), we still need the initialization effect to run.
  const prevOpenRef = useRef(false);
  const prevFileRef = useRef<ImportAudioDialogProps['preselectedFile']>(null);

  // Use centralized model fetching hook
  const {
    availableModels,
    selectedModelKey,
    setSelectedModelKey,
    loadingModels,
    fetchModels,
    resetSelection,
  } = useTranscriptionModels(transcriptModelConfig);

  const handleImportComplete = useCallback((result: ImportResult) => {
    if (result.segments_count === 0) {
      toast.warning('No speech was found in this file', { description: 'The meeting was created without a transcript.' });
    } else {
      toast.success('Import complete', { description: `${result.segments_count} transcript ${result.segments_count === 1 ? 'segment' : 'segments'}` });
    }

    // Refresh meetings list then navigate to the imported meeting
    refetchMeetings();
    onComplete?.();
    onOpenChange(false);
    router.push(`/meeting-details?id=${result.meeting_id}`);
  }, [router, refetchMeetings, onComplete, onOpenChange]);

  const {
    status,
    fileInfo,
    progress,
    error,
    isProcessing,
    selectFile,
    validateFile,
    startImport,
    cancelImport,
    reset,
  } = useImportAudio({
    onComplete: handleImportComplete,
  });

  const loadFile = useCallback((path: string) => {
    validateFile(path).then((info) => {
      if (info) {
        setTitle(info.filename);
      }
    });
  }, [validateFile]);

  // Reset state only when dialog transitions from closed to open
  // This prevents re-initialization when config changes while dialog is already open (Bug #4 & #5)
  useEffect(() => {
    const wasOpen = prevOpenRef.current;
    prevOpenRef.current = open;
    const previousFile = prevFileRef.current;
    prevFileRef.current = preselectedFile;

    // Only initialize when transitioning from closed (false) to open (true)
    if (open && !wasOpen) {
      reset();
      resetSelection();
      setTitle('');
      setTitleModifiedByUser(false);
      setSelectedLang(selectedLanguage || 'auto');
      setShowAdvanced(false);

      // Validate preselected file if provided
      if (preselectedFile) {
        loadFile(preselectedFile.path);
      }

      // Fetch available models using centralized hook
      fetchModels();
    } else if (open && preselectedFile && preselectedFile !== previousFile) {
      // Dropped on the window while the dialog is open
      if (isProcessing) toast.info('Another file is being imported', { description: 'Drop this one again when it is ready.' });
      else loadFile(preselectedFile.path);
    }
  }, [open, preselectedFile, selectedLanguage, transcriptModelConfig, isProcessing, reset, resetSelection, loadFile, fetchModels]);

  // Update title when fileInfo changes
  useEffect(() => {
    if (fileInfo && !title && !titleModifiedByUser) {
      setTitle(fileInfo.filename);
    }
  }, [fileInfo, title, titleModifiedByUser]);

  const selectedModel = useMemo((): ModelOption | undefined => {
    if (!selectedModelKey) return undefined;
    const colonIndex = selectedModelKey.indexOf(':');
    if (colonIndex === -1) return undefined;
    const provider = selectedModelKey.slice(0, colonIndex);
    const name = selectedModelKey.slice(colonIndex + 1);
    return availableModels.find((m) => m.provider === provider && m.name === name);
  }, [selectedModelKey, availableModels]);
  const isParakeetModel = selectedModel?.provider === 'parakeet';

  useEffect(() => {
    const usableLang = languageForModel(selectedLang, selectedModel);
    if (usableLang !== selectedLang) setSelectedLang(usableLang);
  }, [selectedModel, selectedLang]);

  const handleSelectFile = async () => {
    const info = await selectFile();
    if (info) {
      setTitle(info.filename);
    }
  };

  const handleStartImport = async () => {
    if (!fileInfo) return;

    await startImport(
      fileInfo.path,
      title || fileInfo.filename,
      isParakeetModel ? null : selectedLang === 'auto' ? null : selectedLang,
      selectedModel?.name || null,
      selectedModel?.provider || null
    );
  };

  const handleCancel = async () => {
    if (isProcessing) {
      await cancelImport();
      toast.info('Import cancelled');
    }
    onOpenChange(false);
  };

  // Prevent closing during processing
  const handleOpenChange = (newOpen: boolean) => {
    if (!newOpen && isProcessing) {
      return;
    }
    onOpenChange(newOpen);
  };

  const handleEscapeKeyDown = (event: KeyboardEvent) => {
    if (isProcessing) {
      event.preventDefault();
    }
  };

  const handleInteractOutside = (event: Event) => {
    if (isProcessing) {
      event.preventDefault();
    }
  };

  const isValidating = status === 'validating';
  const isComplete = status === 'complete';
  const isChoosing = !isProcessing && !isComplete && !error;
  const [heading, description] = isProcessing
    ? ['Importing audio', 'Keep Meetily open until the transcript is ready.']
    : error
      ? ['Import failed', 'Meetily could not import this file.']
      : isComplete
        ? ['Import complete', 'Opening the meeting...']
        : ['Import audio', 'Make a meeting with a transcript from an audio or video file.'];

  return (
    <Dialog open={open} onOpenChange={handleOpenChange}>
      <DialogContent
        // The cross, the last button here, does nothing while the import runs
        className={cn('flex max-w-[540px] flex-col', isProcessing && '[&>button:last-child]:hidden')}
        onEscapeKeyDown={handleEscapeKeyDown}
        onInteractOutside={handleInteractOutside}
      >
        <DialogHeader>
          <DialogTitle>{heading}</DialogTitle>
          <DialogDescription>{description}</DialogDescription>
        </DialogHeader>

        <div className="-mx-5 min-h-0 space-y-3 overflow-y-auto px-5">
          {isProcessing && <JobProgress progress={progress} />}
          {error && <JobError>{error}</JobError>}

          {isChoosing && !fileInfo && (
            <div className="flex flex-col items-center rounded-card border border-dashed border-line-strong bg-card px-6 py-8 text-center">
              <FileAudio aria-hidden="true" className="mb-3 size-8 text-ink-muted" strokeWidth={1.5} />
              {isValidating ? (
                <p className="flex h-7 items-center gap-2 text-sm">
                  <Loader2 className="size-3.5 animate-spin" /> Checking the file...
                </p>
              ) : (
                <Button variant="secondary" onClick={handleSelectFile}>Choose file</Button>
              )}
              <p className="mt-3 text-sm text-ink-muted">or drop it on the window</p>
              <p className="text-xs text-ink-muted">{getAudioFormatsDisplayList()}</p>
            </div>
          )}

          {isChoosing && fileInfo && (
            <>
              <SettingsGroup>
                <SettingsRow
                  icon={<IconTile icon={FileAudio} color="blue" />}
                  label={<span className="block truncate" title={fileInfo.filename}>{fileInfo.filename}</span>}
                  description={(
                    <span className="tabular-nums">
                      {formatDuration(fileInfo.duration_seconds)} · {formatFileSize(fileInfo.size_bytes)} · {fileInfo.format}
                    </span>
                  )}
                >
                  <Button variant="secondary" onClick={handleSelectFile} disabled={isValidating}>
                    {isValidating && <Loader2 className="animate-spin" />}
                    Change
                  </Button>
                </SettingsRow>
                <SettingsRow label="Title" htmlFor="import-title">
                  <Input
                    id="import-title"
                    className="w-80"
                    value={title}
                    onChange={(e) => {
                      setTitle(e.target.value);
                      setTitleModifiedByUser(true);
                    }}
                    placeholder="Title of the meeting"
                  />
                </SettingsRow>
              </SettingsGroup>

              <button
                type="button"
                aria-expanded={showAdvanced}
                onClick={() => setShowAdvanced(!showAdvanced)}
                className="flex items-center gap-1 rounded-sm px-1 text-sm text-ink-muted hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
              >
                Language and model
                <ChevronDown aria-hidden="true" className={cn('size-3.5 transition-transform', showAdvanced && 'rotate-180')} />
              </button>
              {showAdvanced && (
                <SettingsGroup>
                  <LanguageRow model={selectedModel} value={selectedLang} onChange={setSelectedLang} />
                  <ModelRow
                    models={availableModels}
                    value={selectedModelKey}
                    onChange={setSelectedModelKey}
                    isLoading={loadingModels}
                  />
                </SettingsGroup>
              )}
            </>
          )}
        </div>

        {!isComplete && (
          <DialogFooter>
            {isProcessing ? (
              <Button variant="secondary" onClick={handleCancel}>Cancel</Button>
            ) : error ? (
              <>
                <Button variant="secondary" onClick={() => onOpenChange(false)}>Close</Button>
                <Button onClick={reset}>Try again</Button>
              </>
            ) : (
              <>
                <Button variant="secondary" onClick={() => onOpenChange(false)}>Cancel</Button>
                <Button onClick={handleStartImport} disabled={!fileInfo || isValidating}>Import</Button>
              </>
            )}
          </DialogFooter>
        )}
      </DialogContent>
    </Dialog>
  );
}
