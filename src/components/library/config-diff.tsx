import { useState } from "react"

import { Button } from "@/components/ui/button"
import type { ModSettingPreview } from "@/lib/mod-settings"

export function ConfigDiff({ preview }: { preview: ModSettingPreview }) {
  const [all, setAll] = useState(false)
  const visible = new Set<number>()
  preview.lines.forEach((line, index) => { if (line.kind !== "context") for (let nearby = Math.max(0, index - 2); nearby <= Math.min(preview.lines.length - 1, index + 2); nearby++) visible.add(nearby) })
  return <div className="space-y-2">
    <div className="flex flex-wrap items-center justify-between gap-2"><p className="text-xs text-muted-foreground"><span className="text-emerald-300">+{preview.additions} added</span> · <span className="text-red-300">−{preview.removals} removed</span></p>{preview.lines.length > visible.size && <Button size="xs" variant="ghost" onClick={() => setAll((value) => !value)}>{all ? "Show changes only" : "Show all lines"}</Button>}</div>
    {!preview.additions && !preview.removals && <p className="text-xs text-muted-foreground">No differences.</p>}
    <div data-scroll-overlay="config-diff" className="max-h-64 overflow-auto rounded-lg border border-white/10 bg-black/20 font-mono text-xs leading-5" aria-label="Configuration diff">
      {preview.lines.map((line, index) => all || visible.has(index) ? <div key={index} className={`grid grid-cols-[2rem_2rem_1rem_minmax(0,1fr)] whitespace-pre ${line.kind === "added" ? "bg-emerald-300/10 text-emerald-200" : line.kind === "removed" ? "bg-red-300/10 text-red-200" : "text-muted-foreground"}`}><span className="px-1 text-right opacity-60">{line.oldLine ?? ""}</span><span className="px-1 text-right opacity-60">{line.newLine ?? ""}</span><span>{line.kind === "added" ? "+" : line.kind === "removed" ? "−" : " "}</span><span className="pr-2">{line.text || " "}</span></div> : index === 0 || visible.has(index - 1) ? <p key={index} className="px-2 text-muted-foreground">…</p> : null)}
    </div>
  </div>
}
