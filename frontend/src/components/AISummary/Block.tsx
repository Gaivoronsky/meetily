'use client';

import { Block } from '@/types';
import { useRef, useState, useEffect } from 'react';
import { cn } from '@/lib/utils';

interface BlockProps {
  block: Block;
  isSelected: boolean;
  onTypeChange: (type: Block['type']) => void;
  onChange: (content: string) => void;
  onMouseDown: (e: React.MouseEvent<HTMLDivElement>) => void;
  onMouseEnter: () => void;
  onMouseUp: (e: React.MouseEvent<HTMLDivElement>) => void;
  onKeyDown: (e: React.KeyboardEvent) => void;
  onDelete?: () => void;
  onContextMenu: (e: React.MouseEvent) => void;
  onNavigate?: (direction: 'up' | 'down', cursorPosition: number) => void;
  onCreateNewBlock?: (blockId: string, newBlockContent: string, blockType: Block['type'], currentBlockContent?: string) => void;
}

interface CommandOption {
  id: string;
  label: string;
  type: Block['type'];
  icon: string;
  description: string;
}

const COMMANDS: CommandOption[] = [
  { 
    id: 'text', 
    label: 'Text', 
    type: 'text', 
    icon: 'T', 
    description: 'Just start writing with plain text' 
  },
  { 
    id: 'bullet', 
    label: 'Bullet List', 
    type: 'bullet', 
    icon: '•', 
    description: 'Create a bulleted list' 
  },
  { 
    id: 'h1', 
    label: 'Heading 1', 
    type: 'heading1', 
    icon: 'H1', 
    description: 'Big section heading' 
  },
  { 
    id: 'h2', 
    label: 'Heading 2', 
    type: 'heading2', 
    icon: 'H2', 
    description: 'Medium section heading' 
  },
];

export const BlockComponent: React.FC<BlockProps> = ({
  block,
  isSelected,
  onTypeChange,
  onChange,
  onMouseDown,
  onMouseEnter,
  onMouseUp,
  onKeyDown,
  onDelete,
  onContextMenu,
  onNavigate,
  onCreateNewBlock,
}) => {
  const [showCommands, setShowCommands] = useState(false);
  const [commandFilter, setCommandFilter] = useState('');
  const [selectedCommandIndex, setSelectedCommandIndex] = useState(0);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const commandsRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (isSelected && textareaRef.current) {
      textareaRef.current.focus();
      textareaRef.current.setSelectionRange(0, 0);
    }
  }, [isSelected]);

  useEffect(() => {
    if (showCommands && commandsRef.current) {
      const selectedElement = commandsRef.current.children[selectedCommandIndex] as HTMLElement;
      if (selectedElement) {
        selectedElement.scrollIntoView({ block: 'nearest' });
      }
    }
  }, [selectedCommandIndex, showCommands]);

  const filteredCommands = COMMANDS.filter(cmd => 
    cmd.label.toLowerCase().includes(commandFilter.toLowerCase())
  );

  const handleKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (showCommands) {
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        setSelectedCommandIndex(prev => 
          prev < filteredCommands.length - 1 ? prev + 1 : prev
        );
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        setSelectedCommandIndex(prev => prev > 0 ? prev - 1 : prev);
      } else if (e.key === 'Enter' && filteredCommands.length > 0) {
        e.preventDefault();
        const selectedCommand = filteredCommands[selectedCommandIndex];
        handleCommandSelect(selectedCommand);
      } else if (e.key === 'Escape') {
        // Clear the slash command text when escaping
        const value = textareaRef.current?.value || '';
        const slashIndex = value.lastIndexOf('/');
        if (slashIndex >= 0) {
          onChange(value.slice(0, slashIndex).trimEnd());
        }
        setShowCommands(false);
      }
    } else if (e.key === 'Enter') {
      if (!e.shiftKey && onCreateNewBlock) {
        e.preventDefault();
        const textarea = textareaRef.current;
        if (!textarea) return;

        const cursorPosition = textarea.selectionStart || 0;
        const selectionEnd = textarea.selectionEnd || cursorPosition;
        
        // Get the text before and after the cursor/selection
        const textBeforeCursor = block.content.substring(0, cursorPosition);
        const textAfterCursor = block.content.substring(selectionEnd);
        
        // Create new block with remaining content and pass the updated current block content
        onCreateNewBlock(block.id, textAfterCursor, block.type, textBeforeCursor);
      }
    } else if (e.key === 'Backspace' && onDelete) {
      const textarea = textareaRef.current;
      if (!textarea) return;

      const cursorPosition = textarea.selectionStart || 0;
      const selectionLength = (textarea.selectionEnd || 0) - cursorPosition;
      
      // Only handle backspace at the start of the block (no selection)
      if (cursorPosition === 0 && selectionLength === 0) {
        e.preventDefault();
        
        if (block.content === '') {
          // Empty block - just delete it
          onDelete();
        } else {
          // Block has content - merge with previous block
          e.currentTarget.dataset.mergeContent = block.content;
          onDelete();
        }
      }
    } else if ((e.key === 'ArrowUp' || e.key === 'ArrowDown') && onNavigate) {
      const textarea = textareaRef.current;
      if (!textarea) return;

      const cursorPosition = textarea.selectionStart || 0;
      const isAtStart = cursorPosition === 0;
      const isAtEnd = cursorPosition === textarea.value.length;

      if ((e.key === 'ArrowUp' && isAtStart) || (e.key === 'ArrowDown' && isAtEnd)) {
        e.preventDefault();
        onNavigate(e.key === 'ArrowUp' ? 'up' : 'down', cursorPosition);
      }
    } else if (e.key !== 'Delete' && e.key !== 'Backspace') {
      // Only forward non-deletion events to parent
      onKeyDown(e);
    }
  };

  const handleCommandSelect = (command: CommandOption) => {
    if (!textareaRef.current) return;
    
    // Remove the slash command text completely
    onChange('');
    onTypeChange(command.type);
    setShowCommands(false);
  };

  const handleChange = (e: React.ChangeEvent<HTMLTextAreaElement>) => {
    const value = e.target.value;
    
    if (value.endsWith('/')) {
      setShowCommands(true);
      setCommandFilter('');
      setSelectedCommandIndex(0);
      // Don't add the '/' to the content when entering command mode
      return;
    } else if (showCommands) {
      const slashIndex = value.lastIndexOf('/');
      if (slashIndex >= 0) {
        setCommandFilter(value.slice(slashIndex + 1));
        // Only update content before the slash
        onChange(value.slice(0, slashIndex));
        return;
      } else {
        setShowCommands(false);
      }
    }
    
    onChange(value);
  };

  const textClass = cn(
    '[grid-area:1/1] whitespace-pre-wrap break-words',
    block.color === 'gray' && 'text-ink-muted',
    block.type === 'heading1' && 'text-lg font-bold',
    block.type === 'heading2' && 'font-semibold',
  );

  return (
    <div
      className={cn(
        'relative flex items-start rounded-sm text-[14px] leading-[21px]',
        isSelected ? 'bg-brand-soft' : 'hover:bg-hover',
      )}
      onMouseDown={onMouseDown}
      onMouseEnter={onMouseEnter}
      onMouseUp={onMouseUp}
      onContextMenu={onContextMenu}
    >
      {block.type === 'bullet' && <div aria-hidden="true" className="w-6 shrink-0 py-[3px] text-center">•</div>}

      <div className="relative grid min-w-0 flex-1 py-[3px]">
        {/* The same text gives the field its height at any width */}
        <div aria-hidden="true" className={cn(textClass, 'invisible')}>{block.content}{' '}</div>
        <textarea
          ref={textareaRef}
          value={block.content}
          data-block-id={block.id}
          onChange={handleChange}
          onKeyDown={handleKeyDown}
          onMouseDown={(e) => onMouseDown(e as unknown as React.MouseEvent<HTMLDivElement>)}
          onMouseEnter={onMouseEnter}
          onMouseUp={(e) => onMouseUp(e as unknown as React.MouseEvent<HTMLDivElement>)}
          onContextMenu={onContextMenu}
          rows={1}
          className={cn(
            textClass,
            'w-full resize-none overflow-hidden border-none bg-transparent p-0 placeholder:text-ink-muted focus:outline-none',
          )}
          placeholder="Type '/' for commands..."
        />

        {showCommands && (
          <div
            ref={commandsRef}
            className="absolute left-0 top-full z-50 mt-1 w-64 rounded-lg border border-line-strong bg-popover p-1 shadow-float animate-in fade-in duration-150"
          >
            {filteredCommands.map((cmd, index) => (
              <button
                key={cmd.id}
                type="button"
                className={cn(
                  'flex w-full items-center gap-2.5 rounded-sm px-2 py-1.5 text-left',
                  index === selectedCommandIndex && 'bg-raised',
                )}
                onClick={() => handleCommandSelect(cmd)}
                onMouseEnter={() => setSelectedCommandIndex(index)}
              >
                <span className="flex size-6 shrink-0 items-center justify-center rounded-sm bg-raised text-xs text-ink-muted">
                  {cmd.icon}
                </span>
                <span>
                  <span className="block text-sm">{cmd.label}</span>
                  <span className="block text-xs text-ink-muted">{cmd.description}</span>
                </span>
              </button>
            ))}
          </div>
        )}
      </div>
    </div>
  );
};
