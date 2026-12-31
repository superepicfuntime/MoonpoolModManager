import { Button } from "@/components/ui/button"
import { useState } from "react"
import { preferredReleaseAsset } from "@/lib/release-selection"
import type { Release, ReleaseAsset } from "@/lib/github"
import { isWebSource } from "@/lib/github"

type GithubReleaseProps = {
  release: Release
  busy: boolean
  preferred?: ReleaseAsset
  onDownload: (asset: ReleaseAsset, explicit?: boolean) => void
  onManual?: () => void
}

export function GithubRelease({ release, busy, preferred, onDownload, onManual }: GithubReleaseProps) {
  const supported = release.assets.filter((asset) => asset.supported)
  const [selectedId, setSelectedId] = useState<number | null>(null)
  const selected = preferredReleaseAsset(supported, selectedId) ?? preferred
  const website = isWebSource(release.url)
  return <div className="space-y-3">
    <div><p className="text-sm font-medium">{release.name || release.tag || "Mod release"}</p><p className="text-xs text-muted-foreground">{release.tag ? `Tag: ${release.tag}. ` : "This page does not list a version. Enter it during import review. "}Nothing is staged until you review it.</p></div>
    {release.repository && <p className="text-xs text-muted-foreground">Git repository: {release.repository}</p>}
    {supported.length === 0 && <p className="text-sm text-muted-foreground">{isWebSource(release.url) ? "This site does not offer a public download here. Open the mod page to download it, then import it yourself." : "This release has no supported .zip, .vmod, .7z, .rar, .asi, or .dll assets."}</p>}
    {(!website || supported.length > 1) && supported.map((asset) => <button key={asset.id} type="button" aria-pressed={selected?.id === asset.id} disabled={busy} onClick={() => setSelectedId(asset.id)} className={`flex w-full items-center justify-between gap-3 rounded-lg border p-2 text-left transition-colors ${selected?.id === asset.id ? "border-theme-accent/35 bg-theme-accent/8" : "border-white/8 bg-white/[0.02] hover:border-white/20"}`}>
      <div className="min-w-0"><p className="truncate text-sm font-medium">{asset.name}</p><p className="text-xs text-muted-foreground">{asset.size > 0 ? `${asset.size.toLocaleString()} bytes · ` : ""}{asset.supported ? "Supported asset" : asset.reason ?? "Unsupported format; .zip, .vmod, .7z, .rar, .asi and .dll are supported"}</p></div>
      <span className="shrink-0 text-xs text-theme-accent-soft">{selected?.id === asset.id ? "Selected" : "Select"}</span>
    </button>)}
    {website && supported.length === 1 && <p className="text-xs text-muted-foreground">{supported[0].name}{supported[0].size > 0 ? ` · ${supported[0].size.toLocaleString()} bytes` : ""}</p>}
    {(supported.length > 0 || onManual) && <div className="flex flex-wrap justify-end gap-2">{supported.length > 0 && <Button size="sm" variant="outline" disabled={busy || !selected} onClick={() => { if (selected) onDownload(selected, selectedId === selected.id) }}>Download & Review</Button>}{onManual && <Button size="sm" variant="outline" disabled={busy} onClick={onManual}>Import downloaded file</Button>}</div>}
  </div>
}
