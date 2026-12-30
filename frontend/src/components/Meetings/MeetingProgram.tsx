import React from 'react';
import { ProgramIcon } from '@/components/Dictation/ProgramIcon';
import type { Program } from '@/types';
import { Highlighted } from './MeetingLink';

/** The program of a meeting as it stands below a dictation. For a line with `flex items-center gap-1.5`, where a long name gives way. */
export function MeetingProgram({ program: { id, name }, query = '' }: { program: Program; query?: string }) {
  return (
    <>
      <ProgramIcon id={id} />
      <span title={name} className="max-w-[40%] truncate"><Highlighted text={name} query={query} /></span>
    </>
  );
}
