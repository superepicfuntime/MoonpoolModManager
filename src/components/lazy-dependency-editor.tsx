import { lazy, Suspense } from "react"
import type { DependencyEditorProps } from "./dependency-editor"

const Editor = lazy(() => import("./dependency-editor").then((module) => ({ default: module.DependencyEditor })))

export function DependencyEditor(props: DependencyEditorProps) {
  return <Suspense fallback={<p role="status" className="text-xs text-muted-foreground">Loading dependency editor…</p>}><Editor {...props} /></Suspense>
}
