import { useEffect, useRef, useState } from "react"
import { createPortal } from "react-dom"

type Indicator = { key: string; target: HTMLElement; horizontal: boolean; left: number; top: number; length: number; thumb: number; position: number }

function trackInsets(target: HTMLElement, root: HTMLElement, horizontal: boolean): [number, number] {
  if (target === root) return [12, 12]
  const style = getComputedStyle(target)
  const radius = (value: string) => Math.max(2, Math.ceil((parseFloat(value) || 0) * 0.65))
  return horizontal
    ? [radius(style.borderBottomLeftRadius), radius(style.borderBottomRightRadius)]
    : [radius(style.borderTopRightRadius), radius(style.borderBottomRightRadius)]
}

function trackLength(target: HTMLElement, root: HTMLElement, horizontal: boolean): number {
  const [start, end] = trackInsets(target, root, horizontal)
  const size = target === root ? (horizontal ? window.innerWidth : window.innerHeight) : (horizontal ? target.getBoundingClientRect().width : target.getBoundingClientRect().height)
  return size - start - end
}

export function OverlayScrollbars() {
  const [indicators, setIndicators] = useState<Indicator[]>([])
  const [active, setActive] = useState<string | null>(null)
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null)
  const drag = useRef<{ target: HTMLElement; horizontal: boolean; coordinate: number; scroll: number } | null>(null)

  useEffect(() => {
    const root = document.scrollingElement
    if (!(root instanceof HTMLElement)) return
    let frame = 0
    let previous = ""
    const positions = new Map<HTMLElement, { x: number; y: number }>()
    const targets = () => [root, ...document.querySelectorAll<HTMLElement>("[data-scroll-overlay]")]
    const key = (target: HTMLElement, horizontal: boolean) => `${target === root ? "page" : target.dataset.scrollOverlay}-${horizontal ? "x" : "y"}`
    const update = () => {
      frame = 0
      const next: Indicator[] = []
      for (const target of targets()) {
        const rect = target === root ? { left: 0, top: 0, right: window.innerWidth, bottom: window.innerHeight } : target.getBoundingClientRect()
        const vertical = target === root ? window.innerHeight : target.clientHeight
        const horizontal = target === root ? window.innerWidth : target.clientWidth
        const [verticalStart] = trackInsets(target, root, false)
        const [horizontalStart] = trackInsets(target, root, true)
        const dimensions = [
          { horizontal: false, viewport: vertical, total: target.scrollHeight, scroll: target.scrollTop, length: trackLength(target, root, false), left: rect.right - 8, top: rect.top + verticalStart },
          { horizontal: true, viewport: horizontal, total: target.scrollWidth, scroll: target.scrollLeft, length: trackLength(target, root, true), left: rect.left + horizontalStart, top: rect.bottom - 8 },
        ]
        for (const dimension of dimensions) {
          if (dimension.total <= dimension.viewport + 1 || dimension.length < 30) continue
          const thumb = Math.max(28, dimension.length * dimension.viewport / dimension.total)
          const position = (dimension.length - thumb) * dimension.scroll / (dimension.total - dimension.viewport)
          next.push({ key: key(target, dimension.horizontal), target, horizontal: dimension.horizontal, left: dimension.left, top: dimension.top, length: dimension.length, thumb, position })
        }
      }
      const signature = JSON.stringify(next.map(({ key, left, top, length, thumb, position }) => [key, left, top, length, thumb, position]))
      if (signature !== previous) { previous = signature; setIndicators(next) }
    }
    const schedule = () => { if (!frame) frame = requestAnimationFrame(update) }
    const reveal = (target: HTMLElement | null, horizontal = false) => {
      if (!target) return
      setActive(key(target, horizontal))
      if (timer.current) clearTimeout(timer.current)
      timer.current = setTimeout(() => { if (!drag.current) setActive(null) }, 850)
    }
    const onScroll = (event: Event) => {
      const target = event.target === document ? root : event.target instanceof HTMLElement ? event.target.closest<HTMLElement>("[data-scroll-overlay]") : null
      if (target) {
        const previous = positions.get(target)
        const horizontal = target.scrollWidth > target.clientWidth + 1 && (previous ? target.scrollLeft !== previous.x : target.scrollLeft > 0)
        positions.set(target, { x: target.scrollLeft, y: target.scrollTop })
        reveal(target, horizontal)
      }
      schedule()
    }
    const onPointer = (event: PointerEvent) => {
      const target = event.target instanceof HTMLElement ? event.target.closest<HTMLElement>("[data-scroll-overlay]") : null
      for (const item of target ? [target, root] : [root]) {
        const rect = item === root ? { right: window.innerWidth, bottom: window.innerHeight } : item.getBoundingClientRect()
        if (item.scrollHeight > item.clientHeight + 1 && event.clientX >= rect.right - 12 && event.clientX <= rect.right) reveal(item)
        if (item.scrollWidth > item.clientWidth + 1 && event.clientY >= rect.bottom - 12 && event.clientY <= rect.bottom) reveal(item, true)
      }
    }
    const onKey = (event: KeyboardEvent) => { if (["ArrowDown", "ArrowUp", "PageDown", "PageUp", "Home", "End", " "].includes(event.key)) reveal(event.target instanceof HTMLElement ? event.target.closest<HTMLElement>("[data-scroll-overlay]") ?? root : root) }
    const onMove = (event: PointerEvent) => {
      if (!drag.current) return
      const { target, horizontal, coordinate, scroll } = drag.current
      const viewport = horizontal ? target.clientWidth : target.clientHeight
      const total = horizontal ? target.scrollWidth : target.scrollHeight
      const track = trackLength(target, root, horizontal)
      const thumb = Math.max(28, track * viewport / total)
      const delta = (horizontal ? event.clientX : event.clientY) - coordinate
      const next = track > thumb ? scroll + delta * (total - viewport) / (track - thumb) : scroll
      if (horizontal) target.scrollLeft = next; else target.scrollTop = next
    }
    const onUp = () => { if (!drag.current) return; drag.current = null; if (timer.current) clearTimeout(timer.current); timer.current = setTimeout(() => setActive(null), 450) }
    const observer = new MutationObserver(schedule)
    observer.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ["class", "style"] })
    document.addEventListener("scroll", onScroll, true)
    document.addEventListener("pointermove", onPointer)
    document.addEventListener("keydown", onKey)
    window.addEventListener("resize", schedule)
    window.addEventListener("pointermove", onMove)
    window.addEventListener("pointerup", onUp)
    schedule()
    return () => {
      observer.disconnect()
      document.removeEventListener("scroll", onScroll, true)
      document.removeEventListener("pointermove", onPointer)
      document.removeEventListener("keydown", onKey)
      window.removeEventListener("resize", schedule)
      window.removeEventListener("pointermove", onMove)
      window.removeEventListener("pointerup", onUp)
      if (frame) cancelAnimationFrame(frame)
      if (timer.current) clearTimeout(timer.current)
    }
  }, [])

  return createPortal(indicators.map((indicator) => <div key={indicator.key} data-scrollbar-key={indicator.key} aria-hidden="true" className="overlay-scrollbar" style={{ left: indicator.left, top: indicator.top, width: indicator.horizontal ? indicator.length : 6, height: indicator.horizontal ? 6 : indicator.length, opacity: active === indicator.key ? 1 : 0, pointerEvents: active === indicator.key ? "auto" : "none" }}><div className="overlay-scrollbar-thumb" style={{ left: indicator.horizontal ? indicator.position : 0, top: indicator.horizontal ? 0 : indicator.position, width: indicator.horizontal ? indicator.thumb : 6, height: indicator.horizontal ? 6 : indicator.thumb }} onPointerDown={(event) => { event.preventDefault(); event.currentTarget.setPointerCapture(event.pointerId); drag.current = { target: indicator.target, horizontal: indicator.horizontal, coordinate: indicator.horizontal ? event.clientX : event.clientY, scroll: indicator.horizontal ? indicator.target.scrollLeft : indicator.target.scrollTop } }} /></div>), document.body)
}
