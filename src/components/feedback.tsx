import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react"
import { createPortal } from "react-dom"

import { Button } from "@/components/ui/button"

const FeedbackTarget = createContext<HTMLElement | null | undefined>(undefined)
const FeedbackRegistration = createContext<((element: HTMLDivElement | null) => void) | null>(null)
let feedbackOrder = 0

export function useFeedbackOrder(identity: string): number {
  const current = useRef<{ identity: string; order: number } | null>(null)
  if (!current.current) current.current = { identity, order: ++feedbackOrder }
  if (current.current.identity !== identity) current.current = { identity, order: ++feedbackOrder }
  return current.current.order
}

export function FeedbackHost({ children, modal = false, slot = false }: { children: ReactNode; modal?: boolean; slot?: boolean }) {
  const [target, setTarget] = useState<HTMLDivElement | null>(null)
  return <FeedbackTarget.Provider value={target}><FeedbackRegistration.Provider value={setTarget}>
    {children}
    {!slot && <div ref={setTarget} data-feedback-host={modal ? "modal" : "global"} className={modal
      ? "pointer-events-none sticky bottom-4 z-10 mr-auto flex h-0 w-[min(360px,100%)] flex-col justify-end gap-2"
      : "pointer-events-none fixed bottom-6 right-6 z-[60] flex w-[min(360px,calc(100vw-32px))] flex-col gap-2"} />}
  </FeedbackRegistration.Provider></FeedbackTarget.Provider>
}

export function FeedbackSlot() {
  const register = useContext(FeedbackRegistration)
  const [host, setHost] = useState<HTMLDivElement | null>(null)
  const [expanded, setExpanded] = useState(false)
  const [extra, setExtra] = useState(0)
  const ref = useCallback((element: HTMLDivElement | null) => { setHost(element); register?.(element) }, [register])
  useEffect(() => {
    if (!host) return
    const update = () => {
      const items = [...host.querySelectorAll<HTMLElement>(":scope > [data-feedback-item]")]
      items.sort((a, b) => Number(b.dataset.feedbackKind === "error") - Number(a.dataset.feedbackKind === "error") || Number(b.dataset.feedbackOrder ?? 0) - Number(a.dataset.feedbackOrder ?? 0))
      items.forEach((item, index) => { item.hidden = !expanded && index >= 2; item.style.order = String(index) })
      setExtra(Math.max(0, items.length - 2))
    }
    update()
    const observer = new MutationObserver(update)
    observer.observe(host, { childList: true, subtree: true, attributes: true, attributeFilter: ["data-feedback-order", "data-feedback-kind"] })
    return () => observer.disconnect()
  }, [host, expanded])
  return <div className="pointer-events-none absolute bottom-full left-0 z-10 mb-3 w-full">
    <div ref={ref} data-feedback-host="global" className="pointer-events-none flex max-h-[min(260px,35vh)] w-full flex-col gap-2 overflow-y-auto" />
    {extra > 0 && <Button size="xs" variant="outline" className="pointer-events-auto mt-2 w-full" onClick={() => setExpanded((current) => !current)}>{expanded ? "Show fewer" : `Show ${extra} more`}</Button>}
  </div>
}

export function Feedback({ children }: { children: ReactNode }) {
  const target = useContext(FeedbackTarget)
  const anchor = useRef<HTMLSpanElement>(null)
  const [visible, setVisible] = useState(true)
  useEffect(() => {
    const hidden = anchor.current?.closest("[hidden]")
    if (!hidden) { setVisible(true); return }
    const update = () => setVisible(!hidden.hasAttribute("hidden"))
    update()
    const observer = new MutationObserver(update)
    observer.observe(hidden, { attributes: true, attributeFilter: ["hidden"] })
    return () => observer.disconnect()
  }, [target])
  return <><span ref={anchor} className="hidden" />{target === undefined ? children : target && visible ? createPortal(children, target) : null}</>
}
