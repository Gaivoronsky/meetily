"use client";

import { useEffect } from "react";
import type { PartialBlock, Block } from "@blocknote/core";
import { useCreateBlockNote } from "@blocknote/react";
import { BlockNoteView } from "@blocknote/shadcn";
import { useTheme } from "@/lib/theme";
import "@blocknote/shadcn/style.css";

interface EditorProps {
  initialContent?: Block[];
  onChange?: (blocks: Block[]) => void;
  editable?: boolean;
}

export default function Editor({ initialContent, onChange, editable = true }: EditorProps) {
  const theme = useTheme();
  const editor = useCreateBlockNote({
    initialContent: initialContent as PartialBlock[] | undefined,
    domAttributes: { editor: { 'aria-label': 'Summary' } },
  });

  // Handle content changes
  useEffect(() => {
    if (!onChange) return;
    const unsubscribe = editor.onChange(() => onChange(editor.document));
    return () => {
      if (typeof unsubscribe === 'function') unsubscribe();
    };
  }, [editor, onChange]);

  return <BlockNoteView editor={editor} editable={editable} theme={theme} />;
}
