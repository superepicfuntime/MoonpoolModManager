import assert from "node:assert/strict"
import test from "node:test"
import { discoveryBrowserUrl, discoveryCategory, discoveryRequirements, filterDiscovery } from "../../../src/lib/discovery.ts"
import { isWebSource, sourceLabel } from "../../../src/lib/github.ts"

const mods = [
  { name: "A", url: "https://vise.website/mod/a", source: "VISE", category: "Scripts", compatibility: "1.0", downloads: 5, added: "2026-01-01" },
  { name: "B", url: "https://gta6mods.site/mod/2-b", source: "GTA6Mods", category: "scripts", compatibility: "1.0", downloads: 20, added: "2026-02-01" },
  { name: "C", url: "https://vise.website/mod/c", source: "VISE", category: "Vehicles", compatibility: "2.0", downloads: 30, added: "2026-03-01" },
]

test("discovery combines source, category, and compatibility filters and sorts by popularity", () => {
  assert.deepEqual(filterDiscovery(mods, { source: "", category: "scripts", sort: "popular" }, {}).map((mod) => mod.name), ["B", "A"])
  assert.deepEqual(filterDiscovery(mods, { source: "VISE", category: "scripts", sort: "added" }, {}).map((mod) => mod.name), ["A"])
})

test("discovery sorts installed updates ahead of installed and unknown mods", () => {
  const installed = { "https://vise.website/mod/a": { version: "1" }, "https://gta6mods.site/mod/2-b": { version: "2" } }
  const entries = mods.map((mod) => ({ ...mod, version: mod.name === "A" ? "2" : "2" }))
  assert.deepEqual(filterDiscovery(entries, { source: "", category: "", compatibility: "", sort: "status" }, installed).map((mod) => mod.name), ["A", "B", "C"])
})

test("default source order preserves each provider's listing order", () => {
  assert.deepEqual(filterDiscovery([mods[2], mods[0], mods[1]], { source: "", category: "", sort: "source" }, {}).map((mod) => mod.name), ["C", "A", "B"])
})

test("browser prefers Git, VISE, GTA6Mods, then GTA6 Mods FR", () => {
  const mod = { url: "https://gta6-mods.fr/en/mod/", urls: ["https://gta6mods.site/mod/1-mod", "https://vise.website/mod/mod"] }
  assert.equal(discoveryBrowserUrl(mod), "https://vise.website/mod/mod")
  assert.equal(discoveryBrowserUrl({ ...mod, repository: "owner/repo" }), "https://github.com/owner/repo")
  assert.equal(discoveryBrowserUrl({ ...mod, urls: ["https://gta6mods.site/mod/1-mod"] }), "https://gta6mods.site/mod/1-mod")
})

test("GTA6-Mods.io is recognized independently from GTA6Mods.site", () => {
  assert.equal(isWebSource("https://gta6-mods.io/mods/example"), true)
  assert.equal(isWebSource("https://gta6-mods.io.example.com/mods/example"), false)
  assert.equal(sourceLabel(null, "https://gta6-mods.io/mods/example"), "GTA6-Mods.io")
  assert.equal(discoveryBrowserUrl({ url: "https://gta6-mods.io/mods/example" }), "https://gta6-mods.io/mods/example")
  assert.equal(discoveryCategory("characters"), "Characters")
  assert.equal(discoveryCategory("audio"), "Audio")
})

test("discovery hides bundled VISE and ViceHook requirements but preserves other requirements", () => {
  const dependencies = [{id:"VISE",range:">=1.2.0"},{id:"vicehook",range:">=1.0.0"},{id:"vice-hook",range:null},{id:"base",range:">=2.0.0"},{id:"other",range:null}]
  assert.deepEqual(discoveryRequirements({dependencies}),dependencies.slice(3))
  assert.deepEqual(discoveryRequirements({}),[])
})
