export type ChangelogEntry = { kind: "text" | "item"; text: string }
export type ChangelogSection = { title: string | null; entries: ChangelogEntry[] }
export type ChangelogVersion = { version: string; status: string | null; sections: ChangelogSection[] }

export function parseChangelog(markdown: string): ChangelogVersion[] {
  const versions: ChangelogVersion[] = []
  let version: ChangelogVersion | undefined
  let section: ChangelogSection | undefined
  let entry: ChangelogEntry | undefined

  const flush = () => { entry = undefined }
  const currentSection = () => {
    if (!version) return undefined
    if (!section) {
      section = { title: null, entries: [] }
      version.sections.push(section)
    }
    return section
  }

  for (const line of markdown.replace(/\r\n/g, "\n").split("\n")) {
    const trimmed = line.trim()
    const heading = /^##\s+(\d+\.\d+\.\d+(?:[-+][\w.-]+)?)\s*$/.exec(trimmed)
    if (heading) {
      version = { version: heading[1], status: null, sections: [] }
      versions.push(version)
      section = undefined
      flush()
      continue
    }
    if (!version) continue
    const status = /^<!--\s*Release status:\s*(.+?)\s*-->$/.exec(trimmed)
    if (status) {
      version.status = status[1].replace(/;$/, "")
      flush()
      continue
    }
    if (trimmed.startsWith("<!--")) continue
    const subsection = /^###\s+(.+)$/.exec(trimmed)
    if (subsection) {
      section = { title: subsection[1], entries: [] }
      version.sections.push(section)
      flush()
      continue
    }
    if (!trimmed) {
      flush()
      continue
    }
    const target = currentSection()
    if (!target) continue
    if (trimmed.startsWith("- ")) {
      entry = { kind: "item", text: trimmed.slice(2) }
      target.entries.push(entry)
    } else if (entry) {
      entry.text += ` ${trimmed}`
    } else {
      entry = { kind: "text", text: trimmed }
      target.entries.push(entry)
    }
  }
  return versions
}

export function changelogInline(text: string): Array<{ text: string; kind: "text" | "code" | "bold" }> {
  return text.split(/(`[^`]+`|\*\*[^*]+\*\*)/g).filter(Boolean).map((part) => {
    if (part.startsWith("`") && part.endsWith("`")) return { kind: "code", text: part.slice(1, -1) }
    if (part.startsWith("**") && part.endsWith("**")) return { kind: "bold", text: part.slice(2, -2) }
    return { kind: "text", text: part }
  })
}
