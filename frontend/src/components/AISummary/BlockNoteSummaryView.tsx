"use client";

import React, { useState, useEffect, useCallback, useLayoutEffect, useRef, forwardRef, useImperativeHandle } from 'react';
import { Summary, SummaryDataResponse, SummaryFormat, BlockNoteBlock } from '@/types';
import Editor from '../BlockNoteEditor/Editor';
import { AISummary } from './index';
import { Block } from '@blocknote/core';
import { useCreateBlockNote } from '@blocknote/react';
import { blocksToMarkdownSafely, boldLinesToHeadings } from '@/lib/blocknote-markdown';
import { SummaryEditor } from './SummaryEditor';
import { SummaryParts } from './summaryParts';

interface BlockNoteSummaryViewProps {
  summaryData: SummaryDataResponse | Summary | null;
  /** False while another summary is being written */
  editable?: boolean;
  /** Of the meeting. They stand after the first paragraph, and are no part of the text */
  tasks?: React.ReactNode;
  /** Goes to a second of the transcript */
  onShowTime?: (second: number) => void;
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
/** A time is a button, and whoever uses it does not write */
const isInText = ({ target }: React.SyntheticEvent) => !(target as Element).closest('.summary-time');

/**
 * Tab moves on through the page until somebody really edits the summary. The editor takes every Tab
 * to indent, which would change the text of everyone who only passes by.
 */
function PassTabs({ children }: { children: React.ReactNode }) {
  const isEditing = useRef(false);
  return (
    <div
      className="selectable"
      onPointerDownCapture={(event) => { if (isInText(event)) isEditing.current = true; }}
      onBlurCapture={() => { isEditing.current = false; }}
      onKeyDownCapture={(event) => {
        if (event.key === 'Tab') {
          if (!isEditing.current) event.stopPropagation();
        } else if (isInText(event) && !CONTROL_KEYS.includes(event.key)) {
          isEditing.current = true;
        }
      }}
    >
      {children}
    </div>
  );
}

/**
 * The tasks, over the place that the editor leaves for them. They are not inside of it: there they would get its styles, and
 * it would get their keys.
 */
function TasksInPlace({ parts, children }: { parts: SummaryParts; children: React.ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const tasks = ref.current!;
    const align = () => {
      const { place } = parts;
      tasks.style.visibility = place.isConnected ? '' : 'hidden';
      place.style.height = `${tasks.offsetHeight}px`;
      tasks.style.top = `${place.getBoundingClientRect().top - tasks.parentElement!.getBoundingClientRect().top}px`;
    };
    align();
    // They are as wide as the text, so this also tells when its lines break elsewhere
    const observer = new ResizeObserver(align);
    observer.observe(tasks);
    parts.onDrawn = align;
    return () => {
      observer.disconnect();
      parts.onDrawn = undefined;
    };
  }, [parts]);
  return <div ref={ref} className="absolute inset-x-5 z-10">{children}</div>;
}

export const BlockNoteSummaryView = forwardRef<BlockNoteSummaryViewRef, BlockNoteSummaryViewProps>(({
  summaryData,
  editable = true,
  tasks,
  onShowTime,
  onSave,
  onSummaryChange,
  onDirtyChange
}, ref) => {
  const { format, data } = detectSummaryFormat(summaryData);
  const [isDirty, setIsDirty] = useState(false);
  const [currentBlocks, setCurrentBlocks] = useState<Block[]>([]);
  const isContentLoaded = useRef(false);
  const editCount = useRef(0);

  // Of the editor that is in the page
  const [parts] = useState(() => new SummaryParts());
  parts.onShowTime = onShowTime;

  // Create BlockNote editor for markdown parsing
  const editor = useCreateBlockNote({
    initialContent: undefined,
    domAttributes: { editor: { 'aria-label': 'Summary' } },
    extensions: [parts],
  });

  // Parse markdown to blocks when format is markdown
  useEffect(() => {
    if (format === 'markdown' && data?.markdown && editor) {
      const loadMarkdown = async () => {
        try {
          const blocks = await editor.tryParseMarkdownToBlocks(boldLinesToHeadings(data.markdown));
          editor.transact((change) => {
            // Undo would go back to an empty summary
            change.setMeta('addToHistory', false);
            editor.replaceBlocks(editor.document, blocks);
          });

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
          // As it was written: the editor would put an empty line after every bullet
          if (editCount.current === 0) return boldLinesToHeadings(data.markdown);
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
      <>
        <div className="px-5">{tasks}</div>
        <fieldset disabled={!editable} className="selectable min-w-0">
          <AISummary summary={summaryData as Summary} onSummaryChange={onSummaryChange || (() => { })} />
        </fieldset>
      </>
    );
  }

  return (
    <div className="relative">
      <TasksInPlace parts={parts}>{tasks}</TasksInPlace>
      <PassTabs>
        {format === 'blocknote'
          ? <Editor initialContent={data.summary_json} parts={parts} onChange={handleEditorChange} editable={editable} />
          : <SummaryEditor editor={editor} editable={editable} onChange={() => handleEditorChange(editor.document)} />}
      </PassTabs>
    </div>
  );
});

BlockNoteSummaryView.displayName = 'BlockNoteSummaryView';
