import { Check, Minus } from "lucide-react"
import { useEffect, useRef, type ComponentProps } from "react"

import { cn } from "@/lib/utils"

export function Checkbox({ className, indeterminate = false, ...props }: ComponentProps<"input"> & { indeterminate?: boolean }) {
  const input = useRef<HTMLInputElement>(null)
  useEffect(() => { if (input.current) input.current.indeterminate = indeterminate }, [indeterminate])
  return (
    <span className="relative inline-flex size-4 shrink-0 align-middle">
      <input
        ref={input}
        type="checkbox"
        className={cn("peer size-4 cursor-pointer appearance-none rounded border border-white/25 bg-background transition-colors checked:border-theme-accent checked:bg-theme-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-theme-accent/60 disabled:cursor-not-allowed disabled:opacity-50", indeterminate && "border-theme-accent bg-theme-accent", className)}
        {...props}
      />
      {indeterminate ? <Minus className="pointer-events-none absolute inset-0 m-auto size-3 text-theme-accent-foreground" /> : <Check className="pointer-events-none absolute inset-0 m-auto size-3 text-theme-accent-foreground opacity-0 peer-checked:opacity-100" />}
    </span>
  )
}
