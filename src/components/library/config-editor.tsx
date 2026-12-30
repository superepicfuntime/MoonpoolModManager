import { useMemo, useRef } from "react"

import { configTokens, type ConfigToken } from "@/lib/config-syntax"

const colors: Record<ConfigToken["kind"], string> = {
  plain: "text-foreground", key: "text-sky-300", string: "text-emerald-300", number: "text-amber-200", boolean: "text-violet-300", comment: "text-muted-foreground", section: "text-theme-accent-soft", punctuation: "text-muted-foreground",
}

export function ConfigEditor({ path, value, disabled, onChange }: { path: string; value: string; disabled: boolean; onChange: (value: string) => void }) {
  const tokens = useMemo(() => configTokens(path, value), [path, value])
  const highlight = useRef<HTMLPreElement>(null)
  return <div className="relative overflow-hidden rounded-lg border border-input bg-card focus-within:ring-2 focus-within:ring-theme-accent/60">
    <div aria-hidden="true" className="pointer-events-none absolute inset-0 overflow-hidden p-3 forced-colors:hidden"><pre ref={highlight} className="m-0 whitespace-pre font-mono text-xs leading-5 [tab-size:4]">{tokens.map((token, index) => <span key={index} className={colors[token.kind]}>{token.text.replace(/\r/g, "")}</span>)}{"\n"}</pre></div>
    <textarea aria-label="Configuration text" spellCheck={false} wrap="off" className="relative block h-64 min-h-64 w-full resize-y overflow-auto bg-transparent p-3 font-mono text-xs leading-5 text-transparent caret-foreground outline-none [tab-size:4] selection:bg-theme-accent/25 selection:text-transparent forced-colors:text-[CanvasText] disabled:cursor-not-allowed" value={value} disabled={disabled} onChange={(event) => onChange(event.target.value)} onScroll={(event) => { if (highlight.current) highlight.current.style.transform = `translate(${-event.currentTarget.scrollLeft}px, ${-event.currentTarget.scrollTop}px)` }} />
  </div>
}
