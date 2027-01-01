'use client'

import './globals.css'
import Sidebar from '@/components/Sidebar'
import { SidebarProvider } from '@/components/Sidebar/SidebarProvider'
import { toast } from 'sonner'
import { Messages } from '@/components/Messages'
import "sonner/dist/styles.css"
import { usePathname } from 'next/navigation'
import { useState, useEffect, useCallback } from 'react'
import { listen, UnlistenFn } from '@tauri-apps/api/event'
import { invoke } from '@tauri-apps/api/core'
import { TooltipProvider } from '@/components/ui/tooltip'
import { RecordingStateProvider } from '@/contexts/RecordingStateContext'
import { OllamaDownloadProvider } from '@/contexts/OllamaDownloadContext'
import { TranscriptProvider } from '@/contexts/TranscriptContext'
import { ConfigProvider, useConfig } from '@/contexts/ConfigContext'
import { OnboardingProvider } from '@/contexts/OnboardingContext'
import { OnboardingFlow } from '@/components/onboarding'
import { loadBetaFeatures } from '@/types/betaFeatures'
import { RecordingPostProcessingProvider } from '@/contexts/RecordingPostProcessingProvider'
import { RecordingAnnouncer } from '@/components/RecordingAnnouncer'
import { RecordingInFront } from '@/components/RecordingInFront'
import { RecordingPhaseReporter } from '@/components/RecordingPhaseReporter'
import { RecordingRequestListener } from '@/components/RecordingRequestListener'
import { DamagedSettings } from '@/components/DamagedSettings'
import { DataPlaceNotice } from '@/components/DataPlaceNotice'
import { ClaudeChangesNotice } from '@/components/Dictation/ClaudeChanges'
import { LinkQuestion } from '@/components/LinkQuestion'
import { SharedShortcuts } from '@/components/SharedShortcuts'
import { SpeakerQueueProvider } from '@/contexts/SpeakerQueueContext'
import { MeetingStageProvider } from '@/contexts/MeetingStageContext'
import { Stage } from '@/components/MeetingLight/Stage'
import { ImportAudioDialog, ImportDropOverlay } from '@/components/ImportAudio'
import { ImportDialogProvider, tellImportIsOff } from '@/contexts/ImportDialogContext'
import { SettingsProvider } from '@/contexts/SettingsContext'
import { TasksProvider } from '@/contexts/TasksContext'
import { DictationProvider } from '@/contexts/DictationContext'
import { RecordingWindowProvider } from '@/contexts/RecordingWindowContext'
import { filesFromOutside } from '@/lib/dragOut'
import { followTheme, SET_THEME } from '@/lib/theme'
import { SettingsDialog } from '@/components/Settings/SettingsDialog'
import { isAudioExtension, getAudioFormatsDisplayList } from '@/constants/audioFormats'


// Runs before the first paint: the window has no title bar and is translucent only on macOS.
const SET_PLATFORM = `document.documentElement.dataset.platform = /Mac/.test(navigator.userAgent) ? 'macos' : /Win/.test(navigator.userAgent) ? 'windows' : 'linux'`

// Module-level component — stable reference across RootLayout re-renders.
// Defined here (not inside RootLayout) so React never sees a new function type
// on re-render, which would cause unmount/remount and break initialization logic.
function ConditionalImportDialog({
  showImportDialog,
  handleImportDialogClose,
  importFile,
}: {
  showImportDialog: boolean;
  handleImportDialogClose: (open: boolean) => void;
  importFile: { path: string } | null;
}) {
  const { betaFeatures } = useConfig();

  // Only mount ImportAudioDialog (and its hooks/listeners) when feature is enabled
  if (!betaFeatures.importAndRetranscribe) {
    return null;
  }

  return (
    <ImportAudioDialog
      open={showImportDialog}
      onOpenChange={handleImportDialogClose}
      preselectedFile={importFile}
    />
  );
}

// export { metadata } from './metadata'

export default function RootLayout({
  children,
}: {
  children: React.ReactNode
}) {
  const pathname = usePathname()
  const [showOnboarding, setShowOnboarding] = useState<boolean | null>(null)
  const [onboardingCompleted, setOnboardingCompleted] = useState(false)

  // Import audio state
  const [showDropOverlay, setShowDropOverlay] = useState(false)
  const [showImportDialog, setShowImportDialog] = useState(false)
  const [importFile, setImportFile] = useState<{ path: string } | null>(null)

  useEffect(() => {
    // Check onboarding status first
    invoke<{ completed: boolean } | null>('get_onboarding_status')
      .then((status) => {
        const isComplete = status?.completed ?? false
        setOnboardingCompleted(isComplete)

        setShowOnboarding(!isComplete)
      })
      .catch((error) => {
        console.error('[Layout] Failed to check onboarding status:', error)
        // Default to showing onboarding if we can't check
        setShowOnboarding(true)
        setOnboardingCompleted(false)
      })
  }, [])

  // Disable context menu in production
  useEffect(() => {
    if (process.env.NODE_ENV === 'production') {
      const handleContextMenu = (e: MouseEvent) => e.preventDefault();
      document.addEventListener('contextmenu', handleContextMenu);
      return () => document.removeEventListener('contextmenu', handleContextMenu);
    }
  }, []);
  useEffect(() => {
    // Listen for tray recording toggle request
    const unlisten = listen('request-recording-toggle', () => {
      console.log('[Layout] Received request-recording-toggle from tray');

      if (showOnboarding) {
        toast.error('Finish the setup first', { description: 'Then you can record.' });
      } else {
        // If in main app, forward to useRecordingStart via window event
        console.log('[Layout] Forwarding to start-recording-from-sidebar');
        window.dispatchEvent(new CustomEvent('start-recording-from-sidebar'));
      }
    });

    return () => {
      unlisten.then(fn => fn());
    };
  }, [showOnboarding]);

  // Handle file drop for audio import
  const handleFileDrop = useCallback((paths: string[]) => {
    // Check if beta features are enabled (read from localStorage directly since we're outside ConfigProvider)
    const betaFeatures = loadBetaFeatures();

    if (!betaFeatures.importAndRetranscribe) {
      tellImportIsOff();
      return;
    }

    // Find the first audio file
    const audioFile = paths.find(p => {
      const ext = p.split('.').pop()?.toLowerCase();
      return !!ext && isAudioExtension(ext);
    });

    if (audioFile) {
      console.log('[Layout] Audio file dropped:', audioFile);
      setImportFile({ path: audioFile });
      setShowImportDialog(true);
    } else {
      toast.error('This cannot be imported', { description: `Tandem can import ${getAudioFormatsDisplayList()}.`, duration: 8000 });
    }
  }, []);

  // Listen for drag-drop events
  useEffect(() => {
    if (showOnboarding !== false) return; // Don't handle drops during onboarding

    const unlisteners: UnlistenFn[] = [];
    const cleanedUpRef = { current: false };

    const setupListeners = async () => {
      // Drag enter/over - show overlay only if beta feature is enabled
      const unlistenDragEnter = await listen<{ paths?: string[] }>('tauri://drag-enter', ({ payload }) => {
        if (loadBetaFeatures().importAndRetranscribe && filesFromOutside(payload.paths).length > 0) {
          setShowDropOverlay(true);
        }
      });
      if (cleanedUpRef.current) {
        unlistenDragEnter();
        return;
      }
      unlisteners.push(unlistenDragEnter);

      // Drag leave - hide overlay
      const unlistenDragLeave = await listen('tauri://drag-leave', () => {
        setShowDropOverlay(false);
      });
      if (cleanedUpRef.current) {
        unlistenDragLeave();
        unlisteners.forEach(u => u());
        return;
      }
      unlisteners.push(unlistenDragLeave);

      // Drop - process files
      const unlistenDrop = await listen<{ paths?: string[] }>('tauri://drag-drop', ({ payload }) => {
        setShowDropOverlay(false);
        const files = filesFromOutside(payload.paths);
        if (files.length > 0) handleFileDrop(files);
      });
      if (cleanedUpRef.current) {
        unlistenDrop();
        unlisteners.forEach(u => u());
        return;
      }
      unlisteners.push(unlistenDrop);
    };

    setupListeners();

    return () => {
      cleanedUpRef.current = true;
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, [showOnboarding, handleFileDrop]);

  // Handle import dialog close
  const handleImportDialogClose = useCallback((open: boolean) => {
    setShowImportDialog(open);
    if (!open) {
      setImportFile(null);
    }
  }, []);

  // Handler for ImportDialogProvider - opens import dialog from any child component
  const handleOpenImportDialog = useCallback((filePath?: string | null) => {
    setImportFile(filePath ? { path: filePath } : null);
    setShowImportDialog(true);
  }, []);

  useEffect(followTheme, []);

  const handleOnboardingComplete = () => {
    console.log('[Layout] Onboarding completed, reloading app')
    setShowOnboarding(false)
    setOnboardingCompleted(true)
    // Optionally reload the window to ensure all state is fresh
    window.location.reload()
  }

  return (
    <html lang="en" className="dark" suppressHydrationWarning>
      <head>
        <script dangerouslySetInnerHTML={{ __html: `${SET_PLATFORM};${SET_THEME}` }} />
      </head>
      <body className="font-sans antialiased">
          <RecordingStateProvider>
            <TranscriptProvider>
              <ConfigProvider>
                <OllamaDownloadProvider>
                  <OnboardingProvider>
                      <SidebarProvider>
                        <SpeakerQueueProvider>
                        <MeetingStageProvider>
                        <TooltipProvider>
                          <RecordingPostProcessingProvider>
                            <ImportDialogProvider onOpen={handleOpenImportDialog}>
                            <SettingsProvider>
                            <TasksProvider>
                            <RecordingWindowProvider>
                            <DictationProvider>
                              {/* Nothing until the backend answers, so that the main app does not flash before the setup */}
                              {showOnboarding && <OnboardingFlow onComplete={handleOnboardingComplete} />}
                              {showOnboarding === false && (
                                <div className="flex h-screen">
                                  <RecordingRequestListener />
                                  <RecordingAnnouncer />
                                  <RecordingPhaseReporter />
                                  <RecordingInFront />
                                  <Sidebar />
                                  <Stage>{children}</Stage>
                                  <SettingsDialog />
                                  <LinkQuestion />
                                  <SharedShortcuts />
                                </div>
                              )}
                              {/* Import audio overlay and dialog */}
                              <ImportDropOverlay visible={showDropOverlay} />
                              <ConditionalImportDialog
                                showImportDialog={showImportDialog}
                                handleImportDialogClose={handleImportDialogClose}
                                importFile={importFile}
                              />
                              <ClaudeChangesNotice />
                            </DictationProvider>
                            </RecordingWindowProvider>
                            </TasksProvider>
                            </SettingsProvider>
                            </ImportDialogProvider>
                          </RecordingPostProcessingProvider>
                        </TooltipProvider>
                        </MeetingStageProvider>
                        </SpeakerQueueProvider>
                      </SidebarProvider>
                  </OnboardingProvider>

                </OllamaDownloadProvider>
              </ConfigProvider>
            </TranscriptProvider>
          </RecordingStateProvider>

        <DamagedSettings />
        <DataPlaceNotice />
        {/* Below the header, and in a meeting below the toolbar too: a message under the pointer does not go away.
            At the bottom is the newest text of a recording */}
        <Messages top={pathname === '/meeting-details' ? 106 : 58} />
      </body>
    </html>
  )
}
