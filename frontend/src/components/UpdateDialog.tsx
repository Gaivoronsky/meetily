import React, { useState, useEffect } from 'react';
import { Download } from 'lucide-react';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from './ui/dialog';
import { Button } from './ui/button';
import { Progress } from './ui/progress';
import { updateService, UpdateInfo, UpdateProgress } from '@/services/updateService';
import { check, Update } from '@tauri-apps/plugin-updater';
import { relaunch } from '@tauri-apps/plugin-process';
import { toast } from 'sonner';

interface UpdateDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  updateInfo: UpdateInfo | null;
}

export function UpdateDialog({ open, onOpenChange, updateInfo }: UpdateDialogProps) {
  const [isDownloading, setIsDownloading] = useState(false);
  const [progress, setProgress] = useState<UpdateProgress | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [update, setUpdate] = useState<Update | null>(null);

  useEffect(() => {
    if (open && updateInfo?.available) {
      // Reset state when dialog opens
      setIsDownloading(false);
      setProgress(null);
      setError(null);

      // Get the update object when dialog opens
      check().then((updateResult) => {
        if (updateResult?.available) {
          setUpdate(updateResult);
        } else {
          setError('Update no longer available');
        }
      }).catch((err) => {
        console.error('Failed to get update object:', err);
        setError('Failed to prepare update: ' + (err.message || 'Unknown error'));
      });
    } else {
      // Reset state when dialog closes
      setIsDownloading(false);
      setProgress(null);
      setError(null);
      setUpdate(null);
    }
  }, [open, updateInfo]);

  const handleDownloadAndInstall = async () => {
    // Get update object if not already available
    let updateToUse: Update | null = update;
    if (!updateToUse) {
      try {
        const updateResult = await check();
        if (updateResult?.available) {
          updateToUse = updateResult;
          setUpdate(updateResult);
        } else {
          setError('Update not available');
          return;
        }
      } catch (err: any) {
        setError('Failed to get update: ' + (err.message || 'Unknown error'));
        return;
      }
    }

    // At this point, updateToUse is guaranteed to be non-null
    if (!updateToUse) {
      return; // This should never happen, but TypeScript needs this check
    }

    setIsDownloading(true);
    setError(null);
    setProgress({ downloaded: 0, total: 0, percentage: 0 });

    try {
      let downloaded = 0;
      let contentLength = 0;

      // Use the official Tauri updater API with progress callbacks
      await updateToUse.downloadAndInstall((event) => {
        switch (event.event) {
          case 'Started':
            contentLength = event.data.contentLength || 0;
            setProgress({
              downloaded: 0,
              total: contentLength,
              percentage: 0,
            });
            break;

          case 'Progress':
            downloaded += event.data.chunkLength || 0;
            const percentage = contentLength > 0
              ? Math.round((downloaded / contentLength) * 100)
              : 0;
            setProgress({
              downloaded,
              total: contentLength,
              percentage,
            });
            break;

          case 'Finished':
            setProgress({
              downloaded: contentLength,
              total: contentLength,
              percentage: 100,
            });
            break;
        }
      });

      toast.success('Update installed successfully. The app will restart...');

      // Mark download as complete before closing
      setIsDownloading(false);

      // Close dialog before relaunch
      handleOpenChange(false);

      // Relaunch the app
      await relaunch();
    } catch (err: any) {
      console.error('Update failed:', err);
      setError(err.message || 'Failed to download or install update');
      setIsDownloading(false);
      toast.error('Update failed: ' + (err.message || 'Unknown error'));
    }
  };

  const formatDate = (dateString?: string) => {
    if (!dateString) return '';
    try {
      return new Date(dateString).toLocaleDateString();
    } catch {
      return dateString;
    }
  };

  // Prevent closing the dialog when downloading
  const handleOpenChange = (newOpen: boolean) => {
    // If trying to close while downloading, prevent it
    if (!newOpen && isDownloading) {
      return;
    }
    // Otherwise, allow normal close behavior
    onOpenChange(newOpen);
  };

  // Prevent ESC key from closing dialog during download
  const handleEscapeKeyDown = (event: KeyboardEvent) => {
    if (isDownloading) {
      event.preventDefault();
    }
  };

  // Prevent outside clicks from closing dialog during download
  const handleInteractOutside = (event: Event) => {
    if (isDownloading) {
      event.preventDefault();
    }
  };

  if (!updateInfo?.available) {
    return null;
  }

  const details = [
    { label: 'Current version', value: updateInfo.currentVersion },
    { label: 'New version', value: updateInfo.version },
    ...(updateInfo.date ? [{ label: 'Release date', value: formatDate(updateInfo.date) }] : []),
  ];

  return (
    <Dialog open={open} onOpenChange={handleOpenChange}>
      <DialogContent
        onEscapeKeyDown={handleEscapeKeyDown}
        onInteractOutside={handleInteractOutside}
      >
        <DialogHeader>
          <DialogTitle>
            {isDownloading ? 'Downloading the update' : error ? 'The update failed' : 'Update available'}
          </DialogTitle>
          <DialogDescription>
            {isDownloading
              ? 'The app restarts by itself after the installation.'
              : error
              ? 'Your current version keeps working.'
              : `Version ${updateInfo.version} is available.`}
          </DialogDescription>
        </DialogHeader>

        {!isDownloading && !error && (
          <>
            <dl className="space-y-1.5 text-sm">
              {details.map(({ label, value }) => (
                <div key={label} className="flex justify-between gap-4">
                  <dt className="text-ink-muted">{label}</dt>
                  <dd>{value}</dd>
                </div>
              ))}
            </dl>
            {updateInfo.body && (
              <p className="selectable max-h-40 overflow-y-auto whitespace-pre-wrap rounded-lg bg-card p-3 text-sm">
                {updateInfo.body}
              </p>
            )}
          </>
        )}

        {isDownloading && progress && (
          <div className="space-y-1.5">
            <Progress value={Math.min(progress.percentage, 100)} aria-label="Download" />
            <div className="flex justify-between text-xs tabular-nums text-ink-muted">
              <span>{Math.round(progress.percentage)}%</span>
              {progress.total > 0 && (
                <span>{formatBytes(progress.downloaded)} / {formatBytes(progress.total)}</span>
              )}
            </div>
          </div>
        )}

        {error && <p className="selectable break-words text-sm text-danger-ink">{error}</p>}

        {!isDownloading && (
          <DialogFooter>
            {error ? (
              <Button variant="secondary" onClick={() => handleOpenChange(false)}>Close</Button>
            ) : (
              <>
                <Button variant="secondary" onClick={() => handleOpenChange(false)}>Later</Button>
                <Button onClick={handleDownloadAndInstall}><Download /> Download and install</Button>
              </>
            )}
          </DialogFooter>
        )}
      </DialogContent>
    </Dialog>
  );
}

function formatBytes(bytes: number): string {
  if (bytes === 0) return '0 Bytes';
  const k = 1024;
  const sizes = ['Bytes', 'KB', 'MB', 'GB'];
  const i = Math.floor(Math.log(bytes) / Math.log(k));
  return Math.round(bytes / Math.pow(k, i) * 100) / 100 + ' ' + sizes[i];
}
