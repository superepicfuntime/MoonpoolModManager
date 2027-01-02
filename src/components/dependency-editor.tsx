import { Plus, Trash2 } from "lucide-react"

import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { Input } from "@/components/ui/input"
import { dependencyBounds, dependencyRange } from "@/lib/dependencies"

export type DependencyEditorProps = {
  value: string
  onChange: (value: string) => void
}

export function DependencyEditor({ value, onChange }: DependencyEditorProps) {
  const rows = value ? value.split("\n") : [""]

  function update(index: number, field: "id" | "minimum" | "maximum" | "minOperator" | "maxOperator" | "optional", next: string) {
    const updated = [...rows]
    const [id = "", rangeValue="", optional=""] = (updated[index] ?? "").split("|")
    const nextId = field === "id" ? next : id
    const current = rangeValue
    const bounds = dependencyBounds(current)
    const nextRange = field === "id" || field === "optional" || (bounds.advanced && (field === "minOperator" || field === "maxOperator")) ? current : dependencyRange(field === "minimum" ? next : bounds.minimum, field === "maximum" ? next : bounds.maximum, field === "minOperator" ? next : bounds.minOperator, field === "maxOperator" ? next : bounds.maxOperator)
    updated[index] = nextId || nextRange ? `${nextId}|${nextRange}${field==="optional" ? next==="true" ? "|optional" : "" : optional ? "|optional" : ""}` : ""
    onChange(updated.join("\n"))
  }

  return <div className="space-y-2">
    {rows.map((row, index) => {
      const [id = "", current = "", optional=""] = row.split("|")
      const bounds = dependencyBounds(current)
      const existing = bounds.advanced ? `Existing range: ${current}. Enter a minimum or maximum to replace it.` : undefined
      return <div key={index} className="grid gap-2 md:grid-cols-[1fr_1fr_1fr_auto_auto]">
        <Input aria-label={`Dependency ${index + 1} mod ID`} value={id} onChange={(event) => update(index, "id", event.target.value)} placeholder="example-mod" />
        <div className="flex gap-1"><select aria-label={`Dependency ${index + 1} minimum comparison`} value={bounds.minOperator} onChange={(event) => update(index, "minOperator", event.target.value)} className="h-8 rounded-lg border border-input bg-card px-1 text-xs"><option value=">=">&gt;=</option><option value=">">&gt;</option></select><Input aria-label={`Dependency ${index + 1} minimum version`} aria-description={existing} title={existing} value={bounds.minimum} onChange={(event) => update(index, "minimum", event.target.value)} placeholder="Minimum" /></div>
        <div className="flex gap-1"><select aria-label={`Dependency ${index + 1} maximum comparison`} value={bounds.maxOperator} onChange={(event) => update(index, "maxOperator", event.target.value)} className="h-8 rounded-lg border border-input bg-card px-1 text-xs"><option value="<=">&lt;=</option><option value="<">&lt;</option></select><Input aria-label={`Dependency ${index + 1} maximum version`} aria-description={existing} title={existing} value={bounds.maximum} onChange={(event) => update(index, "maximum", event.target.value)} placeholder="Maximum" /></div>
        <label className="flex items-center gap-2 whitespace-nowrap text-xs"><Checkbox aria-label={`Dependency ${index + 1} optional`} checked={optional === "optional"} onChange={(event) => update(index, "optional", String(event.target.checked))} />Optional</label>
        <Button type="button" variant="ghost" size="icon" aria-label={`Remove dependency ${index + 1}`} onClick={() => onChange(rows.filter((_, rowIndex) => rowIndex !== index).join("\n"))}><Trash2 /></Button>
      </div>
    })}
    <Button type="button" variant="outline" size="sm" onClick={() => onChange(value ? `${value}\n` : "\n")}><Plus data-icon="inline-start" />Add dependency</Button>
  </div>
}
