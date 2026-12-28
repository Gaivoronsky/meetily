import * as React from "react"
import type { LucideIcon } from "lucide-react"

import { cn } from "@/lib/utils"

const COLORS = { orange: "bg-tile-orange", blue: "bg-tile-blue", grey: "bg-tile-grey", clay: "bg-clay-500" }

/** A small colored square with an icon. The only bright color in lists and menus. */
export function IconTile({ icon: Icon, color, className }: { icon: LucideIcon; color: keyof typeof COLORS; className?: string }) {
  return (
    <span className={cn("flex size-[19px] shrink-0 items-center justify-center rounded-[5px] text-white", COLORS[color], className)}>
      <Icon aria-hidden="true" className="size-3" strokeWidth={2.25} />
    </span>
  )
}
