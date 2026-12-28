import * as React from "react"
import { Slot } from "@radix-ui/react-slot"
import { cva, type VariantProps } from "class-variance-authority"

import { cn } from "@/lib/utils"

const buttonVariants = cva(
  "inline-flex items-center justify-center gap-1.5 whitespace-nowrap rounded-md text-sm transition-[background-color,filter,opacity] focus-visible:[outline-style:solid] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring disabled:pointer-events-none disabled:opacity-40 [&_svg]:pointer-events-none [&_svg]:size-3.5 [&_svg]:shrink-0",
  {
    variants: {
      variant: {
        default: "bg-primary text-primary-foreground hover:brightness-110 active:brightness-95",
        destructive: "bg-destructive text-destructive-foreground hover:brightness-110 active:brightness-95",
        // Claude works here
        clay: "bg-clay-600 text-white hover:brightness-110 active:brightness-95",
        outline: "border border-line-strong bg-control text-ink hover:bg-raised",
        secondary: "bg-raised text-ink hover:bg-raised-hover",
        ghost: "text-ink-muted hover:bg-raised hover:text-ink",
        // Round button in a page header
        glass: "rounded-full bg-raised text-ink shadow-glass hover:bg-raised-hover",
        link: "text-brand-ink underline-offset-4 hover:underline",
      },
      size: {
        default: "h-7 px-3",
        sm: "h-6 rounded-sm px-2.5 text-ctl",
        lg: "h-9 rounded-lg px-5",
        icon: "size-7",
      },
    },
    defaultVariants: {
      variant: "default",
      size: "default",
    },
  }
)

export interface ButtonProps
  extends React.ButtonHTMLAttributes<HTMLButtonElement>,
    VariantProps<typeof buttonVariants> {
  asChild?: boolean
}

const Button = React.forwardRef<HTMLButtonElement, ButtonProps>(
  ({ className, variant, size, asChild = false, ...props }, ref) => {
    const Comp = asChild ? Slot : "button"
    return (
      <Comp
        className={cn(buttonVariants({ variant, size, className }))}
        ref={ref}
        {...props}
      />
    )
  }
)
Button.displayName = "Button"

export { Button, buttonVariants }
