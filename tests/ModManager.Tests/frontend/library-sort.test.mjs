import assert from "node:assert/strict"
import test from "node:test"
import { librarySort, sortLibraryMods } from "../../../src/lib/library-sort.ts"
import { matchesLibraryFilter } from "../../../src/lib/library-filters.ts"

const mod = (id, name, addedAt, repository = null) => ({ id, name, addedAt, repository, source: "archive" })
const source = (mod) => mod.repository ?? "Archive"
const mods = [mod("b", "Beta", "2026-01-02", "GitLab"), mod("a", "Alpha", "2026-01-03"), mod("c", "Gamma", "2026-01-01", "GitHub")]
const updates = { b: { comparison: "newer" } }

test("default name sorting prioritizes available updates", () => {
  assert.deepEqual(sortLibraryMods(mods, "default", updates, source).map((mod) => mod.id), ["b", "a", "c"])
  assert.deepEqual(sortLibraryMods(mods, "name", updates, source).map((mod) => mod.id), ["a", "b", "c"])
  assert.equal(librarySort("invalid"), "default")
})

test("default sorting puts updates, staged mods, deployed mods, then disabled mods in alphabetical groups", () => {
  const items = [
    { ...mod("a", "Alpha"), status: "enabled" },
    { ...mod("b", "Beta"), status: "disabled" },
    { ...mod("c", "Charlie"), status: "staged" },
    { ...mod("d", "Delta"), status: "staged" },
    { ...mod("z", "Zulu"), status: "enabled" },
  ]
  const updates = { z: { comparison: "newer" }, d: { comparison: "manual" }, b: { comparison: "newer" } }
  assert.deepEqual(sortLibraryMods(items, "default", updates, source).map((mod) => mod.id), ["d", "z", "c", "a", "b"])
  assert.deepEqual(sortLibraryMods(items, "name", updates, source).map((mod) => mod.id), ["a", "b", "c", "d", "z"])
  assert.deepEqual(sortLibraryMods(items, "default", {}, source).map((mod) => mod.id), ["c", "d", "a", "z", "b"])
  assert.deepEqual(sortLibraryMods([{ ...mod("y", "Yankee"), status: "disabled" }, items[1]], "default", {}, source).map((mod) => mod.id), ["b", "y"])
})

test("any notice shares the update priority without changing explicit name sorting", () => {
  const items = [{ ...mod("a", "Alpha"), status: "enabled" }, { ...mod("z", "Zulu"), status: "enabled" }]
  assert.deepEqual(sortLibraryMods([{ ...items[0], status: "disabled" }, items[1]], "default", {}, source, { a: {} }).map((mod) => mod.id), ["z", "a"])
  assert.deepEqual(sortLibraryMods(items, "default", {}, source, { z: {} }).map((mod) => mod.id), ["z", "a"])
  assert.deepEqual(sortLibraryMods(items, "name", {}, source, { z: {} }).map((mod) => mod.id), ["a", "z"])
})

test("date and source sorting are explicit, and update status groups checked mods", () => {
  assert.deepEqual(sortLibraryMods(mods, "date-newest", updates, source).map((mod) => mod.id), ["a", "b", "c"])
  assert.deepEqual(sortLibraryMods(mods, "date-oldest", updates, source).map((mod) => mod.id), ["c", "b", "a"])
  assert.deepEqual(sortLibraryMods(mods, "source", updates, source).map((mod) => mod.id), ["a", "c", "b"])
  assert.deepEqual(sortLibraryMods(mods, "updates", { ...updates, a: { comparison: "same" } }, source).map((mod) => mod.id), ["b", "a", "c"])
  const disabled={...mod("off","Off"),status:"disabled"}
  assert.deepEqual(sortLibraryMods([disabled,mods[2]],"updates",{off:{comparison:"newer"}},source).map((mod)=>mod.id),["off","c"])
  assert.equal(matchesLibraryFilter(disabled,"updates",{off:{comparison:"newer"}},{},{},{},{}),true)
  assert.equal(matchesLibraryFilter(disabled,"updates",{},{off:{changed:["file"],added:[],removed:[]}}, {},{},{}),true)
})
