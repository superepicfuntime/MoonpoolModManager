import markdown from "../../CHANGELOG.md?raw"
import { Modal } from "@/components/ui/modal"
import { changelogInline, parseChangelog, type ChangelogEntry } from "@/lib/changelog"

const versions = parseChangelog(markdown)

function entryGroups(entries: ChangelogEntry[]): ChangelogEntry[][] {
  return entries.reduce<ChangelogEntry[][]>((groups, entry) => {
    const last = groups[groups.length - 1]
    if (entry.kind === "item" && last?.[0].kind === "item") last.push(entry)
    else groups.push([entry])
    return groups
  }, [])
}

function Entry({ entry }: { entry: ChangelogEntry }) {
  return <>{changelogInline(entry.text).map((part, index) => part.kind === "code"
    ? <code key={index} className="rounded bg-white/8 px-1 py-0.5 text-[0.9em] text-foreground">{part.text}</code>
    : part.kind === "bold" ? <strong key={index} className="font-semibold text-foreground">{part.text}</strong> : part.text)}</>
}

export function ChangelogDialog({ version, onClose, onCloseAutoFocus }: { version: string; onClose: () => void; onCloseAutoFocus: () => void }) {
  return <Modal open title="Changelog" description="What changed in Moonpool Mod Manager, newest releases first." onClose={onClose} onCloseAutoFocus={onCloseAutoFocus}>
    <div className="space-y-6">
      {versions.map((release) => <section key={release.version} aria-labelledby={`changelog-${release.version}`} className="space-y-3 border-b border-white/8 pb-5 last:border-0 last:pb-0">
        <div className="flex flex-wrap items-center gap-2"><h3 id={`changelog-${release.version}`} className="text-base font-semibold">{release.version}</h3>{release.version === version && <span className="rounded-full border border-theme-accent/25 bg-theme-accent/10 px-2 py-0.5 text-xs text-theme-accent-soft">Current version</span>}</div>
        {release.status && <p className="text-xs text-muted-foreground">{release.status}</p>}
        {release.sections.map((section, index) => <div key={index} className="space-y-2">
          {section.title && <h4 className="text-sm font-semibold">{section.title}</h4>}
          {entryGroups(section.entries).map((group, groupIndex) => group[0].kind === "item"
            ? <ul key={groupIndex} className="list-disc space-y-1 pl-5 text-sm text-muted-foreground">{group.map((entry, entryIndex) => <li key={entryIndex}><Entry entry={entry} /></li>)}</ul>
            : <p key={groupIndex} className="text-sm text-muted-foreground"><Entry entry={group[0]} /></p>)}
        </div>)}
      </section>)}
    </div>
  </Modal>
}
