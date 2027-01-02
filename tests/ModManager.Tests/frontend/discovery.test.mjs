import assert from "node:assert/strict"
import test from "node:test"
import { discoveryBrowserUrl, discoveryCategory, discoveryPage, discoveryRequirements, filterDiscovery } from "../../../src/lib/discovery.ts"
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

test("hide installed filters staged, disabled and deployed mods across matched URLs", () => {
  const entries = [
    { ...mods[0], installedId: "a", installedStatus: "staged" },
    { ...mods[1], installedId: "b", installedStatus: "disabled" },
    { ...mods[2], installedStatus: "enabled" },
    { name: "D", url: "https://vise.website/mod/d", urls: ["https://gta6-mods.io/mods/d"] },
    { name: "E", url: "https://vise.website/mod/e", repository: "owner/e" },
    { name: "F", url: "https://vise.website/mod/f" },
  ]
  const installed = { "https://gta6-mods.io/mods/d": { version: "1" }, "https://github.com/owner/e": { version: "1" } }
  assert.deepEqual(filterDiscovery(entries, { source: "", category: "", sort: "source", hideInstalled: true }, installed).map((mod) => mod.name), ["F"])
  assert.equal(filterDiscovery(entries, { source: "", category: "", sort: "source", hideInstalled: false }, installed).length, 6)
  assert.deepEqual(filterDiscovery(entries, { source: "VISE", category: "Scripts", sort: "source", hideInstalled: true }, installed), [])
})

test("discovery pairs odd pages with the next result without duplicates or dropping entries", async () => {
  const filters = { source: "", category: "", sort: "source" }
  const raw = [
    { mods: [mods[0], mods[1], mods[2]], errors: [], hasMore: true },
    { mods: [{ name: "D" }, { name: "E" }, { name: "F" }], errors: [], hasMore: true },
    { mods: [{ name: "G" }], errors: [], hasMore: false },
  ]
  const calls = []
  const load = async (page) => { calls.push(page); return raw[page - 1] }
  assert.deepEqual((await discoveryPage(1, filters, {}, load)).mods.map((mod) => mod.name), ["A", "B", "C", "D"])
  assert.deepEqual((await discoveryPage(2, filters, {}, load)).mods.map((mod) => mod.name), ["E", "F"])
  assert.equal((await discoveryPage(2, filters, {}, load)).hasMore, true)
  assert.deepEqual((await discoveryPage(3, filters, {}, load)).mods.map((mod) => mod.name), ["G"])
  assert.equal((await discoveryPage(3, filters, {}, load)).hasMore, false)
  assert.deepEqual(raw[1].mods.map((mod) => mod.name), ["D", "E", "F"])
})

test("discovery keeps a filtered empty page navigable and balances the last available page", async () => {
  const filters = { source: "", category: "", sort: "source", hideInstalled: true }
  const raw = [
    { mods: [{ name: "A", installedId: "a" }], errors: [], hasMore: true },
    { mods: [{ name: "B" }], errors: [], hasMore: false },
  ]
  const load = async (page) => raw[page - 1]
  assert.deepEqual(await discoveryPage(1, filters, {}, load), { mods: [], errors: [], hasMore: true })
  assert.deepEqual(await discoveryPage(2, filters, {}, load), { mods: [{ name: "B" }], errors: [], hasMore: false })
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
