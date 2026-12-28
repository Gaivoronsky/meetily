'use client';

import { Section as SectionType, Block } from '@/types';
import { BlockComponent } from './Block';
import { EditableTitle } from '../EditableTitle';
import { Trash2 } from 'lucide-react';
import { Button } from '@/components/ui/button';

interface SectionProps {
  section: SectionType;
  sectionKey: string;
  selectedBlocks: string[];
  onBlockTypeChange: (blockId: string, type: Block['type']) => void;
  onBlockChange: (blockId: string, content: string) => void;
  onBlockMouseDown: (blockId: string, e: React.MouseEvent<HTMLDivElement>) => void;
  onBlockMouseEnter: (blockId: string) => void;
  onBlockMouseUp: (blockId: string, e: React.MouseEvent<HTMLDivElement>) => void;
  onKeyDown: (e: React.KeyboardEvent, blockId: string, newBlockContent?: string) => void;
  onTitleChange?: (sectionKey: string, title: string) => void;
  onSectionDelete?: (sectionKey: string) => void;
  onBlockDelete: (blockId: string, mergeContent?: string) => void;
  onContextMenu: (e: React.MouseEvent) => void;
  onBlockNavigate?: (blockId: string, direction: 'up' | 'down', cursorPosition: number) => void;
  onCreateNewBlock?: (blockId: string, newBlockContent: string, blockType: Block['type']) => void;
}

export const Section: React.FC<SectionProps> = ({
  section,
  sectionKey,
  selectedBlocks,
  onBlockTypeChange,
  onBlockChange,
  onBlockMouseDown,
  onBlockMouseEnter,
  onBlockMouseUp,
  onKeyDown,
  onTitleChange,
  onSectionDelete,
  onBlockDelete,
  onContextMenu,
  onBlockNavigate,
  onCreateNewBlock,
}) => {
  return (
    <section className="mb-6">
      <div className="group mb-1 flex items-center gap-1">
        <div className="min-w-0 flex-1">
          <EditableTitle
            title={section.title}
            onSave={(title) => onTitleChange?.(sectionKey, title)}
            label="Section title"
            className="-ml-[5px] h-7 text-lg font-bold"
          />
        </div>
        {onSectionDelete && (
          <Button
            variant="ghost"
            size="icon"
            title="Delete section"
            aria-label={`Delete the section ${section.title}`}
            className="opacity-0 focus-visible:opacity-100 group-hover:opacity-100"
            onClick={() => onSectionDelete(sectionKey)}
          >
            <Trash2 />
          </Button>
        )}
      </div>
      {(section.blocks || []).map((block) => (
        <BlockComponent
          key={block.id}
          block={block}
          isSelected={selectedBlocks.includes(block.id)}
          onTypeChange={(type) => onBlockTypeChange(block.id, type)}
          onChange={(content) => onBlockChange(block.id, content)}
          onMouseDown={(e) => onBlockMouseDown(block.id, e)}
          onMouseEnter={() => onBlockMouseEnter(block.id)}
          onMouseUp={(e) => onBlockMouseUp(block.id, e)}
          onKeyDown={(e) => {
            const newBlockContent = (e.currentTarget as HTMLTextAreaElement).dataset.newBlockContent;
            onKeyDown(e, block.id, newBlockContent);
          }}
          onDelete={() => {
            const textarea = document.querySelector(`[data-block-id="${block.id}"]`) as HTMLTextAreaElement;
            const mergeContent = textarea?.dataset.mergeContent;
            onBlockDelete(block.id, mergeContent);
          }}
          onContextMenu={onContextMenu}
          onNavigate={onBlockNavigate ?
            (direction, cursorPosition) => onBlockNavigate(block.id, direction, cursorPosition)
            : undefined}
          onCreateNewBlock={onCreateNewBlock}
        />
      ))}
    </section>
  );
};
