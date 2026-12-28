"use client";

import React, { useState, useEffect, useCallback, useRef, forwardRef, useImperativeHandle } from 'react';
import dynamic from 'next/dynamic';
import { Summary, SummaryDataResponse, SummaryFormat, BlockNoteBlock } from '@/types';
import { AISummary } from './index';
import { Block } from '@blocknote/core';
import { useCreateBlockNote } from '@blocknote/react';
import { BlockNoteView } from '@blocknote/shadcn';
import { useTheme } from '@/lib/theme';
import { blocksToMarkdownSafely, boldLinesToHeadings } from '@/lib/blocknote-markdown';
import "@blocknote/shadcn/style.css";

// Dynamically import BlockNote Editor to avoid SSR issues
const Editor = dynamic(() => import('../BlockNoteEditor/Editor'), { ssr: false });

interface BlockNoteSummaryViewProps {
  summaryData: SummaryDataResponse | Summary | null;
  /** False while another summary is being written */
  editable?: boolean;
  onSave?: (data: { markdown?: string; summary_json?: BlockNoteBlock[] }) => Promise<void>;
  onSummaryChange?: (summary: Summary) => void;
  onDirtyChange?: (isDirty: boolean) => void;
}

export interface BlockNoteSummaryViewRef {
  saveSummary: () => Promise<void>;
  getMarkdown: () => Promise<string>;
  isDirty: boolean;
}

// Format detection helper
function detectSummaryFormat(data: any): { format: SummaryFormat; data: any } {
  // Priority 1: BlockNote format (has summary_json)
  if (Array.isArray(data?.summary_json)) {
    return { format: 'blocknote', data };
  }
  // Priority 2: Markdown format
  if (data?.markdown && typeof data.markdown === 'string') {
    return { format: 'markdown', data };
  }
  // Sections of old versions
  return { format: 'legacy', data };
}

const CONTROL_KEYS = ['Shift', 'Control', 'Alt', 'Meta', 'Escape'];

/**
 * Tab moves on through the page until somebody really edits the summary. The editor takes every Tab
 * to indent, which would change the text of everyone who only passes by.
 */
function PassTabs({ children }: { children: React.ReactNode }) {
  const isEditing = useRef(false);
  return (
    <div
      onPointerDownCapture={() => { isEditing.current = true; }}
      onBlurCapture={() => { isEditing.current = false; }}
      onKeyDownCapture={(event) => {
        if (event.key === 'Tab') {
          if (!isEditing.current) event.stopPropagation();
        } else if (!CONTROL_KEYS.includes(event.key)) {
          isEditing.current = true;
        }
      }}
    >
      {children}
    </div>
  );
}

export const BlockNoteSummaryView = forwardRef<BlockNoteSummaryViewRef, BlockNoteSummaryViewProps>(({
  summaryData,
  editable = true,
  onSave,
  onSummaryChange,
  onDirtyChange
}, ref) => {
  const theme = useTheme();
  const { format, data } = detectSummaryFormat(summaryData);
  const [isDirty, setIsDirty] = useState(false);
  const [currentBlocks, setCurrentBlocks] = useState<Block[]>([]);
  const isContentLoaded = useRef(false);
  const editCount = useRef(0);

  // Create BlockNote editor for markdown parsing
  const editor = useCreateBlockNote({
    initialContent: undefined,
    domAttributes: { editor: { 'aria-label': 'Summary' } },
  });

  // Parse markdown to blocks when format is markdown
  useEffect(() => {
    if (format === 'markdown' && data?.markdown && editor) {
      const loadMarkdown = async () => {
        try {
          const blocks = await editor.tryParseMarkdownToBlocks(boldLinesToHeadings(data.markdown));
          editor.replaceBlocks(editor.document, blocks);

          // Delay to ensure editor has finished rendering before allowing onChange
          setTimeout(() => {
            isContentLoaded.current = true;
          }, 100);
        } catch (err) {
          console.error('Failed to parse the summary:', err);
        }
      };
      loadMarkdown();
    }
  }, [format, data?.markdown, editor]);

  // Set content loaded flag for blocknote format
  useEffect(() => {
    if (format === 'blocknote' && data?.summary_json) {
      // Delay to ensure editor has finished rendering
      setTimeout(() => {
        isContentLoaded.current = true;
      }, 100);
    }
  }, [format, data?.summary_json]);

  const handleEditorChange = useCallback((blocks: Block[]) => {
    // Only set dirty flag if content has finished loading
    if (isContentLoaded.current) {
      editCount.current += 1;
      setCurrentBlocks(blocks);
      setIsDirty(true);
    }
  }, []);

  // Notify parent of dirty state changes
  useEffect(() => {
    if (onDirtyChange) {
      onDirtyChange(isDirty);
    }
  }, [isDirty, onDirtyChange]);

  const handleSave = useCallback(async () => {
    if (!onSave || !isDirty) return;
    const savedEdits = editCount.current;

    // Generate markdown from current blocks; preserve BlockNote JSON even if markdown conversion fails.
    const markdownResult = await blocksToMarkdownSafely(editor, currentBlocks, {
      source: 'BlockNoteSummaryView.handleSave',
    });

    const saveData: { markdown?: string; summary_json?: BlockNoteBlock[] } = {
      summary_json: currentBlocks as unknown as BlockNoteBlock[]
    };

    if (markdownResult.markdown !== undefined) {
      saveData.markdown = markdownResult.markdown;
    }

    await onSave(saveData);
    // What was typed meanwhile is not saved yet
    if (editCount.current === savedEdits) setIsDirty(false);
  }, [onSave, isDirty, currentBlocks, editor]);

  // Expose methods to parent via ref
  useImperativeHandle(ref, () => ({
    saveSummary: handleSave,
    getMarkdown: async () => {
      try {
        // For markdown format - use the main editor
        if (format === 'markdown' && editor) {
          const markdownResult = await blocksToMarkdownSafely(editor, editor.document, {
            source: 'BlockNoteSummaryView.getMarkdown.markdown',
            fallbackMarkdown: data?.markdown,
          });
          return markdownResult.markdown || '';
        }

        // For blocknote format - use currentBlocks state
        if (format === 'blocknote') {
          const blocks = currentBlocks.length > 0
            ? currentBlocks
            : (data?.summary_json as unknown as Block[] | undefined) || [];

          if (blocks.length > 0 && editor) {
            const markdownResult = await blocksToMarkdownSafely(editor, blocks, {
              source: 'BlockNoteSummaryView.getMarkdown.blocknote',
              fallbackMarkdown: data?.markdown,
            });
            return markdownResult.markdown || '';
          }
          // Fallback: if we have the original data with markdown
          if (data?.markdown) {
            return data.markdown;
          }
        }

        // For legacy format - return empty (handled by parent)
        return '';
      } catch (err) {
        console.error('Failed to generate markdown:', err);
        return '';
      }
    },
    isDirty
  }), [handleSave, isDirty, editor, format, currentBlocks, data]);

  if (format === 'legacy') {
    return (
      <fieldset disabled={!editable} className="min-w-0">
        <AISummary summary={summaryData as Summary} onSummaryChange={onSummaryChange || (() => { })} />
      </fieldset>
    );
  }

  // Render BlockNote format (has summary_json)
  if (format === 'blocknote') {
    return <PassTabs><Editor initialContent={data.summary_json} onChange={handleEditorChange} editable={editable} /></PassTabs>;
  }

  // Render Markdown format (parse and display in BlockNote)
  return (
    <PassTabs>
      <BlockNoteView
        editor={editor}
        editable={editable}
        onChange={() => {
          if (isContentLoaded.current) {
            handleEditorChange(editor.document);
          }
        }}
        theme={theme}
      />
    </PassTabs>
  );
});

BlockNoteSummaryView.displayName = 'BlockNoteSummaryView';
