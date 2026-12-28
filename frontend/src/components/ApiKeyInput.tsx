import React, { useState } from 'react';
import { Eye, EyeOff, Lock, Unlock } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { cn } from '@/lib/utils';

interface ApiKeyInputProps {
  id: string;
  value: string;
  onChange: (value: string) => void;
  /** A saved key is locked against accidental changes. An empty one never is. */
  isLocked: boolean;
  onLockedChange: (isLocked: boolean) => void;
}

export function ApiKeyInput({ id, value, onChange, isLocked, onLockedChange }: ApiKeyInputProps) {
  const [isVisible, setIsVisible] = useState(false);
  const [isLockVibrating, setIsLockVibrating] = useState(false);
  const hasKey = !!value.trim();
  const isReadOnly = isLocked && hasKey;

  const pointAtLock = () => {
    setIsLockVibrating(true);
    setTimeout(() => setIsLockVibrating(false), 500);
  };

  return (
    <div className="relative w-56">
      <Input
        id={id}
        type={isVisible ? 'text' : 'password'}
        value={value}
        onChange={(event) => {
          // Otherwise the first letter of a new key would lock the field
          if (isLocked) onLockedChange(false);
          onChange(event.target.value);
        }}
        disabled={isReadOnly}
        placeholder="Enter your API key"
        className="pr-14"
      />
      {isReadOnly && <div onClick={pointAtLock} className="absolute inset-0 cursor-not-allowed rounded-md" />}
      <div className="absolute inset-y-0 right-0.5 flex items-center">
        {hasKey && (
          <Button
            type="button"
            variant="ghost"
            size="icon"
            className={cn('size-6', isLockVibrating && 'animate-vibrate text-danger-ink')}
            title={isLocked ? 'Unlock to edit' : 'Lock to prevent editing'}
            aria-label={isLocked ? 'Unlock to edit' : 'Lock to prevent editing'}
            onClick={() => onLockedChange(!isLocked)}
          >
            {isLocked ? <Lock /> : <Unlock />}
          </Button>
        )}
        <Button
          type="button"
          variant="ghost"
          size="icon"
          className="size-6"
          title={isVisible ? 'Hide the key' : 'Show the key'}
          aria-label={isVisible ? 'Hide the key' : 'Show the key'}
          onClick={() => setIsVisible(!isVisible)}
        >
          {isVisible ? <EyeOff /> : <Eye />}
        </Button>
      </div>
    </div>
  );
}
