import { Button } from "@/components/ui/button"
import { useEffect, useState } from "react"
import { preferredReleaseAsset } from "@/lib/release-selection"
import type { Release, ReleaseAsset } from "@/lib/github"
import { isWebSource } from "@/lib/github"
import { getGameLaunch } from "@/lib/settings"
import { linuxAsset } from "@/lib/platform"
import { RunnerCompatibility } from "@/components/runner-compatibility"

type GithubReleaseProps = {
  release: Release
  busy: boolean
  preferred?: ReleaseAsset
  onDownload: (asset: ReleaseAsset, explicit?: boolean) => void
  onManual?: () => void
}

export function GithubRelease({ release, busy, preferred, onDownload, onManual }: GithubReleaseProps) {
  const supported = release.assets.filter((asset) => asset.supported && !linuxAsset(asset.name))
  const [selectedId, setSelectedId] = useState<number | null>(null)
  const [runner,setRunner]=useState<string|null>(null)
  useEffect(()=>{ let active=true; getGameLaunch().then((launch)=>{if(active)setRunner(launch.target)}).catch((error:unknown)=>console.warn("Could not determine runner compatibility",error)); return()=>{active=false} },[])
  const selected = preferredReleaseAsset(supported, selectedId) ?? (preferred?.supported && !linuxAsset(preferred.name) ? preferred : undefined)
  const website = isWebSource(release.url)
  return <div className="space-y-3">
    <div><p className="text-sm font-medium">{release.name || release.tag || "Mod release"}</p><p className="flex items-center gap-1.5 text-xs text-muted-foreground"><RunnerCompatibility runners={release.runners} target={runner} /><span>{release.tag ? `Tag: ${release.tag}. ` : "This page does not list a version. Enter it during import review. "}Nothing is staged until you review it.</span></p></div>
    {release.repository && <p className="text-xs text-muted-foreground">Git repository: {release.repository}</p>}
    {supported.length === 0 && <p className="text-sm text-muted-foreground">{release.linuxOnly || release.assets.some((asset)=>linuxAsset(asset.name)) ? "No Windows-compatible assets were found. Linux-only assets are hidden; you can import a Windows download manually." : isWebSource(release.url) ? "This site does not offer a public download here. Open the mod page to download it, then import it yourself." : "This release has no supported .zip, .vmod, .7z, .rar, .asi, or .dll assets."}</p>}
    {(!website || supported.length > 1) && supported.map((asset) => <button key={asset.id} type="button" aria-pressed={selected?.id === asset.id} disabled={busy} onClick={() => setSelectedId(asset.id)} className={`flex w-full items-center justify-between gap-3 rounded-lg border p-2 text-left transition-colors ${selected?.id === asset.id ? "border-theme-accent/35 bg-theme-accent/8" : "border-white/8 bg-white/[0.02] hover:border-white/20"}`}>
      <div className="min-w-0"><p className="truncate text-sm font-medium">{asset.name}</p><p className="text-xs text-muted-foreground">{asset.size > 0 ? `${asset.size.toLocaleString()} bytes · ` : ""}{asset.supported ? "Supported asset" : asset.reason ?? "Unsupported format; .zip, .vmod, .7z, .rar, .asi and .dll are supported"}</p></div>
      <span className="shrink-0 text-xs text-theme-accent-soft">{selected?.id === asset.id ? "Selected" : "Select"}</span>
    </button>)}
    {website && supported.length === 1 && <p className="text-xs text-muted-foreground">{supported[0].name}{supported[0].size > 0 ? ` · ${supported[0].size.toLocaleString()} bytes` : ""}</p>}
    {onManual && <button type="button" aria-label="Import downloaded file" disabled={busy} onClick={onManual} className="flex min-h-8 w-full items-center justify-between gap-3 rounded-lg border border-white/8 bg-white/[0.02] px-2 py-1 text-left text-xs transition-colors hover:border-white/20 disabled:cursor-not-allowed disabled:opacity-50"><span className="font-medium">Import downloaded file</span><span className="shrink-0 text-muted-foreground">Choose file</span></button>}
    {(supported.length > 0 || onManual) && <div data-release-actions className="flex justify-end"><Button size="sm" className="bg-theme-accent text-theme-accent-foreground hover:bg-theme-accent-hover" disabled={busy || !selected} onClick={() => { if (selected) onDownload(selected, selectedId === selected.id) }}>Download & Review</Button></div>}
  </div>
}
