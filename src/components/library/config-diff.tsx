import { useState } from "react"

import { Button } from "@/components/ui/button"
import type { ModSettingPreview, ModSettingValue } from "@/lib/mod-settings"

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

export function ConfigNewSettings({ settings }: { settings: ModSettingValue[] }) {
  return <div className="space-y-2"><p className="text-xs font-medium text-theme-accent-soft">New settings</p>{settings.length ? <div className="max-h-64 overflow-auto rounded-lg border border-white/10"><table className="w-full text-left text-xs"><thead className="border-b border-white/10 text-muted-foreground"><tr><th className="px-2 py-1 font-medium">Setting</th><th className="px-2 py-1 font-medium">New value</th></tr></thead><tbody>{settings.map((item, index) => <tr key={`${item.section}:${item.key}:${index}`} className="border-b border-white/5 last:border-0"><td className="px-2 py-1"><span className="font-medium">{item.key}</span>{item.section && <span className="ml-1 text-muted-foreground">({item.section})</span>}</td><td className="whitespace-pre-wrap break-all px-2 py-1 text-emerald-200">{item.value || "(empty)"}</td></tr>)}</tbody></table></div> : <p className="text-xs text-muted-foreground">No new settings. Existing values will be carried into the new template; layout and comments are not shown as changes.</p>}</div>
}
