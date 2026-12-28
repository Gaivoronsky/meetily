import * as React from "react"

import { cn } from "@/lib/utils"

interface PageHeaderProps {
  title?: React.ReactNode
  /** Below the title */
  details?: React.ReactNode
  /** Left of the title, such as a back button */
  leading?: React.ReactNode
  /** Buttons on the right */
  children?: React.ReactNode
  className?: string
}

/** Top of a page. The window has no title bar on macOS, so this strip moves the window. */
export function PageHeader({ title, details, leading, children, className }: PageHeaderProps) {
  return (
    <header
      data-tauri-drag-region="deep"
      className={cn("flex h-[50px] shrink-0 items-center gap-2 pl-5 pr-3", className)}
    >
      {leading}
      <div className="min-w-0 flex-1">
        <h1 className="truncate text-sm font-semibold text-ink">{title}</h1>
        {details}
      </div>
      {children}
    </header>
  )
}
