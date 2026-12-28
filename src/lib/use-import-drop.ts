import { useEffect, useRef, useState, type DragEvent } from "react"

const native = () => Boolean((window as Window & { __TAURI_INTERNALS__?: { metadata?: { currentWebview?: unknown } } }).__TAURI_INTERNALS__?.metadata?.currentWebview)

function filePaths(data: DataTransfer | null): string[] {
  if (!data) return []
  return Array.from(data.files).flatMap((file) => {
    const path = (file as File & { path?: string }).path
    return path ? [path] : []
  })
}

export function useImportDrop(enabled: boolean, onDrop: (paths: string[]) => void) {
  const [dragging, setDragging] = useState(false)
  const depth = useRef(0)
  const previous = useRef<{ key: string; time: number } | null>(null)
  const onDropRef = useRef(onDrop)
  onDropRef.current = onDrop
  function drop(paths: string[]) {
    const key = JSON.stringify(paths)
    const now = Date.now()
    if (!paths.length || previous.current?.key === key && now - previous.current.time < 750) return
    previous.current = { key, time: now }
    onDropRef.current(paths)
  }
  useEffect(() => {
    if (!enabled) { depth.current = 0; setDragging(false); return }
    if (!native()) return
    let active = true
    let unlisten: (() => void) | undefined
    void import("@tauri-apps/api/webviewWindow").then(({ getCurrentWebviewWindow }) => getCurrentWebviewWindow().onDragDropEvent((event) => {
      if (!active) return
      if (event.payload.type === "enter" || event.payload.type === "over") setDragging(true)
      else if (event.payload.type === "leave") setDragging(false)
      else { setDragging(false); drop(event.payload.paths) }
    })).then((stop) => { if (active) unlisten = stop; else stop() }).catch((error: unknown) => console.error("Could not listen for mod drops", error))
    return () => { active = false; unlisten?.() }
  }, [enabled])
  function enter(event: DragEvent) {
    if (!enabled || !event.dataTransfer.types.includes("Files")) return
    event.preventDefault(); depth.current++; setDragging(true)
  }
  function over(event: DragEvent) {
    if (!enabled || !event.dataTransfer.types.includes("Files")) return
    event.preventDefault(); event.dataTransfer.dropEffect = "copy"; setDragging(true)
  }
  function leave() {
    if (!enabled) return
    depth.current = Math.max(0, depth.current - 1)
    if (!depth.current) setDragging(false)
  }
  function dropped(event: DragEvent) {
    if (!enabled || !event.dataTransfer.types.includes("Files")) return
    event.preventDefault(); depth.current = 0; setDragging(false)
    const paths = filePaths(event.dataTransfer)
    if (paths.length) drop(paths)
    else if (!native()) onDropRef.current([])
  }
  return { dragging, handlers: { onDragEnter: enter, onDragOver: over, onDragLeave: leave, onDrop: dropped } }
}
