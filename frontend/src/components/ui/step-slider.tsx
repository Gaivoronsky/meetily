import * as React from "react"

import { cn } from "@/lib/utils"

interface StepSliderProps<T extends string> {
  id?: string
  /** From the left to the right, each with the name that is shown and said */
  steps: ReadonlyArray<readonly [value: T, name: string]>
  value: T
  onValueChange: (value: T) => void
  disabled?: boolean
  "aria-describedby"?: string
}

/** The thumb of the native slider is so wide, and the drawn one has to be where that is */
const THUMB = 16
const place = (index: number, count: number) => `calc((100% - ${THUMB}px) * ${index / (count - 1)})`

/**
 * A few choices that go from less to more, with the name of the chosen one beside them. The native slider lies invisible
 * over the drawn one: it has the keys and the pointer, and tells VoiceOver what it is.
 */
export function StepSlider<T extends string>({ steps, value, onValueChange, disabled, ...props }: StepSliderProps<T>) {
  const index = Math.max(steps.findIndex(([step]) => step === value), 0)
  const name = steps[index][1]
  return (
    <div className={cn("flex items-center gap-3", disabled && "opacity-40")}>
      <div className="relative h-5 w-40">
        <input
          type="range" min={0} max={steps.length - 1} step={1} value={index} aria-valuetext={name} disabled={disabled}
          onChange={(event) => {
            const next = steps[Number(event.target.value)][0]
            if (next !== value) onValueChange(next)
          }}
          className="peer absolute inset-0 z-10 m-0 size-full appearance-none opacity-0 [&::-webkit-slider-thumb]:size-4 [&::-webkit-slider-thumb]:appearance-none"
          {...props}
        />
        <span aria-hidden="true" className="absolute inset-x-0 top-2 h-1 rounded-full bg-raised" />
        {steps.map(([step], at) => (
          <span key={step} aria-hidden="true" className="absolute top-2 flex h-1 w-4 justify-center" style={{ left: place(at, steps.length) }}>
            <span className="size-1 rounded-full bg-ink-muted" />
          </span>
        ))}
        <span
          aria-hidden="true" style={{ left: place(index, steps.length) }}
          className="absolute top-0.5 size-4 rounded-full bg-brand-bright shadow transition-[left] duration-150 ease-out motion-reduce:transition-none peer-focus-visible:[outline-style:solid] peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2 peer-focus-visible:outline-ring"
        />
      </div>
      {/* As wide as the longest one, so that the slider stands still. VoiceOver has it from the slider */}
      <span aria-hidden="true" className="grid text-ctl">
        {steps.map(([step, other]) => <span key={step} className={cn("col-start-1 row-start-1", other !== name && "invisible")}>{other}</span>)}
      </span>
    </div>
  )
}
