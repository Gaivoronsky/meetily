"use client"

import * as React from "react"
import * as TabsPrimitive from "@radix-ui/react-tabs"

import { cn } from "@/lib/utils"

const Tabs = TabsPrimitive.Root

/** The background of the chosen tab. It slides to the next one. */
function Chosen() {
  const own = React.useRef<HTMLSpanElement>(null)
  const [{ left, width, slides }, setPlace] = React.useState({ left: 0, width: 0, slides: false })
  React.useLayoutEffect(() => {
    const list = own.current?.parentElement
    if (!list) return
    const look = () => {
      const tab = list.querySelector<HTMLElement>(":scope > [data-state=active]")
      // At first, and when a hidden list appears, it stands there at once
      setPlace((last) => ({ left: tab?.offsetLeft ?? 0, width: tab?.offsetWidth ?? 0, slides: last.width > 0 }))
    }
    const choices = new MutationObserver(look)
    // Another choice, or a tab that comes, goes, moves or gets another name
    choices.observe(list, { subtree: true, childList: true, characterData: true, attributeFilter: ["data-state"] })
    const sizes = new ResizeObserver(look)
    sizes.observe(list)
    look()
    return () => {
      choices.disconnect()
      sizes.disconnect()
    }
  }, [])
  return (
    <span
      ref={own}
      aria-hidden="true"
      className={cn(
        "absolute inset-y-px rounded-[6px] bg-raised [&:has(~[data-state=active]:disabled)]:opacity-40",
        slides && "transition-[left,width] duration-150 ease-out"
      )}
      style={{ left, width }}
    />
  )
}

const TabsList = React.forwardRef<
  React.ElementRef<typeof TabsPrimitive.List>,
  React.ComponentPropsWithoutRef<typeof TabsPrimitive.List>
>(({ className, children, ...props }, ref) => (
  <TabsPrimitive.List
    ref={ref}
    className={cn(
      "relative inline-flex h-7 items-center rounded-md border border-line bg-control p-px text-ink-muted",
      className
    )}
    {...props}
  >
    <Chosen />
    {children}
  </TabsPrimitive.List>
))
TabsList.displayName = TabsPrimitive.List.displayName

const TabsTrigger = React.forwardRef<
  React.ElementRef<typeof TabsPrimitive.Trigger>,
  React.ComponentPropsWithoutRef<typeof TabsPrimitive.Trigger>
>(({ className, ...props }, ref) => (
  <TabsPrimitive.Trigger
    ref={ref}
    className={cn(
      "relative inline-flex h-full items-center justify-center gap-1.5 whitespace-nowrap rounded-[6px] px-2.5 text-ctl transition-colors hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-40 data-[state=active]:text-ink [&_svg]:size-3.5",
      className
    )}
    {...props}
  />
))
TabsTrigger.displayName = TabsPrimitive.Trigger.displayName

const TabsContent = React.forwardRef<
  React.ElementRef<typeof TabsPrimitive.Content>,
  React.ComponentPropsWithoutRef<typeof TabsPrimitive.Content>
>(({ className, ...props }, ref) => (
  <TabsPrimitive.Content
    ref={ref}
    className={cn(
      "mt-2 focus-visible:outline-none",
      className
    )}
    {...props}
  />
))
TabsContent.displayName = TabsPrimitive.Content.displayName

export { Tabs, TabsList, TabsTrigger, TabsContent }
