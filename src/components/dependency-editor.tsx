import { Plus, Trash2 } from "lucide-react"

import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"

type DependencyEditorProps = {
  value: string
  onChange: (value: string) => void
}

export function DependencyEditor({ value, onChange }: DependencyEditorProps) {
  const rows = value ? value.split("\n") : [""]

  function update(index: number, field: "id" | "range", next: string) {
    const updated = [...rows]
    const [id = "", ...range] = (updated[index] ?? "").split("|")
    const nextId = field === "id" ? next : id
    const nextRange = field === "range" ? next : range.join("|")
    updated[index] = nextId || nextRange ? `${nextId}|${nextRange}` : ""
    onChange(updated.join("\n"))
  }

  return <div className="space-y-2">
    {rows.map((row, index) => {
      const [id = "", ...range] = row.split("|")
      return <div key={index} className="grid gap-2 md:grid-cols-[1fr_1fr_auto]">
        <Input aria-label={`Dependency ${index + 1} mod ID`} value={id} onChange={(event) => update(index, "id", event.target.value)} placeholder="example-mod" />
        <Input aria-label={`Dependency ${index + 1} version range`} value={range.join("|")} onChange={(event) => update(index, "range", event.target.value)} placeholder=">=1.2.0 <2.0.0" />
        <Button type="button" variant="ghost" size="icon" aria-label={`Remove dependency ${index + 1}`} onClick={() => onChange(rows.filter((_, rowIndex) => rowIndex !== index).join("\n"))}><Trash2 /></Button>
      </div>
    })}
    <Button type="button" variant="outline" size="sm" onClick={() => onChange(value ? `${value}\n` : "\n")}><Plus data-icon="inline-start" />Add dependency</Button>
  </div>
}
