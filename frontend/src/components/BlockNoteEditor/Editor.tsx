"use client";

import type { PartialBlock, Block } from "@blocknote/core";
import { useCreateBlockNote } from "@blocknote/react";
import { SummaryEditor } from "@/components/AISummary/SummaryEditor";
import type { SummaryParts } from "@/components/AISummary/summaryParts";

interface EditorProps {
  initialContent?: Block[];
  parts: SummaryParts;
  onChange: (blocks: Block[]) => void;
  editable: boolean;
}

export default function Editor({ initialContent, parts, onChange, editable }: EditorProps) {
  const editor = useCreateBlockNote({
    initialContent: initialContent as PartialBlock[] | undefined,
    domAttributes: { editor: { 'aria-label': 'Summary' } },
    extensions: [parts],
  });

  return <SummaryEditor editor={editor} editable={editable} onChange={() => onChange(editor.document)} />;
}
