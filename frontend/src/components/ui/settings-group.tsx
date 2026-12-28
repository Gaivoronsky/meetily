import * as React from "react"
import { Loader2 } from "lucide-react"

import { Button } from "@/components/ui/button"
import { cn } from "@/lib/utils"

interface SettingsGroupProps {
  title?: React.ReactNode
  description?: React.ReactNode
  /** Right of the title */
  action?: React.ReactNode
  /** Small text below the card */
  footer?: React.ReactNode
  children: React.ReactNode
  className?: string
}

/** A titled card with rows, as in the settings of macOS. Its children are SettingsRow or SettingsBlock. */
export function SettingsGroup({ title, description, action, footer, children, className }: SettingsGroupProps) {
  return (
    <section className={cn("space-y-2", className)}>
      {(title || action) && (
        <div className="flex items-end justify-between gap-3">
          <div className="min-w-0">
            {title && <h3 className="text-sm font-medium text-ink">{title}</h3>}
            {description && <p className="text-xs text-ink-muted">{description}</p>}
          </div>
          {action}
        </div>
      )}
      <div className="rounded-card border border-line bg-card px-4 [&>*+*]:border-t">{children}</div>
      {footer && <p className="text-xs text-ink-muted">{footer}</p>}
    </section>
  )
}

interface SettingsRowProps {
  label: React.ReactNode
  description?: React.ReactNode
  /** Connects the label with a control that has this id */
  htmlFor?: string
  icon?: React.ReactNode
  /** The control on the right */
  children?: React.ReactNode
  className?: string
}

export function SettingsRow({ label, description, htmlFor, icon, children, className }: SettingsRowProps) {
  const Label = htmlFor ? "label" : "div"
  return (
    <div className={cn("flex min-h-[46px] items-center justify-between gap-4 py-2.5", className)}>
      {icon}
      <div className="min-w-0 flex-1">
        <Label htmlFor={htmlFor} className="block text-sm text-ink">{label}</Label>
        {/* For `aria-describedby` of a control whose description is a warning or a consequence */}
        {description && <div id={htmlFor && `${htmlFor}-about`} className="text-xs text-ink-muted">{description}</div>}
      </div>
      {children && <div className="flex shrink-0 items-center gap-2">{children}</div>}
    </div>
  )
}

/** Anything that needs the whole width of the card. */
export function SettingsBlock({ children, className }: { children: React.ReactNode; className?: string }) {
  return <div className={cn("py-3", className)}>{children}</div>
}

/** Appears only if loading takes a noticeable time. */
export function SettingsLoading({ children }: { children: React.ReactNode }) {
  return (
    <p role="status" className="flex items-center gap-2 text-sm text-ink-muted animate-in fade-in fill-mode-both delay-300">
      <Loader2 className="size-3.5 animate-spin" /> {children}
    </p>
  )
}

/** A row that says what could not be loaded. */
export function SettingsError({ message, error, onRetry }: { message: string; error: string; onRetry: () => void }) {
  return (
    <SettingsRow label={message} description={<span className="selectable break-words">{error}</span>}>
      <Button variant="outline" onClick={onRetry}>Try again</Button>
    </SettingsRow>
  )
}
