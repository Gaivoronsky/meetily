import React from 'react';
import { ChevronDown } from 'lucide-react';

/** The current choice in a menu button of the summary toolbar. In a narrow toolbar only the icon stays. */
export function ToolbarLabel({ children }: { children: React.ReactNode }) {
  return (
    <>
      <span className="hidden max-w-44 truncate @[33rem]:group-data-[roomy=true]/toolbar:inline @[50rem]:inline">{children}</span>
      <ChevronDown className="hidden !size-3 @[50rem]:block" />
    </>
  );
}
