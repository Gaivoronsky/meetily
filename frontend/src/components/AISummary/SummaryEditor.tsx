import React from 'react';
import type { BlockNoteEditor } from '@blocknote/core';
import { FormattingToolbar, FormattingToolbarController, type FormattingToolbarProps, getFormattingToolbarItems } from '@blocknote/react';
import { BlockNoteView } from '@blocknote/shadcn';
import { useTheme } from '@/lib/theme';
import '@blocknote/shadcn/style.css';

/** Over selected text. Without the buttons for the alignment and the colors, which Markdown does not have, it fits into a narrow panel */
export const TextToolbar = (props: FormattingToolbarProps) => (
  <FormattingToolbar {...props}>
    {getFormattingToolbarItems(props.blockTypeSelectItems).filter(({ key }) => !/^(textAlign|colorStyle)/.test(String(key)))}
  </FormattingToolbar>
);

interface SummaryEditorProps {
  editor: BlockNoteEditor;
  editable: boolean;
  onChange: () => void;
}

export function SummaryEditor({ editor, editable, onChange }: SummaryEditorProps) {
  return (
    // No menu beside a block: Tauri takes every drop, so nothing could be moved with its handle. The list of emojis would
    // open at the colon of a time, and take the next Enter
    <BlockNoteView editor={editor} editable={editable} onChange={onChange} theme={useTheme()} sideMenu={false} formattingToolbar={false} emojiPicker={false}>
      {/* It would be empty while nothing can be changed */}
      {editable && <FormattingToolbarController formattingToolbar={TextToolbar} />}
    </BlockNoteView>
  );
}
