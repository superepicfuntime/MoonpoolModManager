import { ChevronLeft, ChevronRight } from "lucide-react"
import { useEffect, useState, type RefObject } from "react"

import { Button } from "@/components/ui/button"
import { horizontalScrollState } from "@/lib/scroll-position"

export function HorizontalScrollHint({ target, label }: { target: RefObject<HTMLElement | null>; label: string }) {
  const [state, setState] = useState({ overflow: false, left: false, right: false })

  useEffect(() => {
    const element = target.current
    if (!element) return
    const update = () => setState((current) => {
      const next = horizontalScrollState(element.clientWidth, element.scrollWidth, element.scrollLeft)
      return current.overflow === next.overflow && current.left === next.left && current.right === next.right ? current : next
    })
    const observer = new ResizeObserver(update)
    observer.observe(element)
    const mutations = new MutationObserver(update)
    mutations.observe(element, { childList: true, subtree: true, characterData: true, attributes: true, attributeFilter: ["class", "style"] })
    element.addEventListener("scroll", update, { passive: true })
    window.addEventListener("resize", update)
    update()
    return () => {
      observer.disconnect()
      mutations.disconnect()
      element.removeEventListener("scroll", update)
      window.removeEventListener("resize", update)
    }
  }, [target])

  if (!state.overflow) return null

  function scroll(direction: number) {
    const element = target.current
    if (element) element.scrollBy({ left: direction * Math.max(120, element.clientWidth * 0.75) })
  }

  return <div className="flex flex-wrap items-center justify-between gap-2 border-b border-white/6 px-4 py-2 text-xs text-muted-foreground">
    <p>{label}</p>
    <div className="flex gap-1">
      <Button type="button" variant="outline" size="icon-sm" aria-label="Scroll left" title="Scroll left" disabled={!state.left} onClick={() => scroll(-1)}><ChevronLeft /></Button>
      <Button type="button" variant="outline" size="icon-sm" aria-label="Scroll right" title="Scroll right" disabled={!state.right} onClick={() => scroll(1)}><ChevronRight /></Button>
    </div>
  </div>
}
