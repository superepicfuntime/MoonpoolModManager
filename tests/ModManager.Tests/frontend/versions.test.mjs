import assert from "node:assert/strict"
import test from "node:test"
import { folderVersion, importVersion } from "../../../src/lib/versions.ts"

test("linked semantic versions beat package suffixes without losing prereleases", () => {
  assert.equal(importVersion("4.0.0-VISE", "v4.0.0"), "4.0.0")
  assert.equal(importVersion("4.0.0-rc2-VISE", "v4.0.0-rc2"), "4.0.0-rc2")
  assert.equal(importVersion("4.0.0-rc2", "v4.0.0"), "4.0.0")
  assert.equal(importVersion("1.0.0", "release-one"), "1.0.0")
  assert.equal(importVersion(null, "release-one"), "release-one")
})

test("folder updates append an iterator and skip versions already staged", () => {
  assert.equal(folderVersion("1.0.0", "1.0.0", "1.0.1", ["1.0.0", "1.0.1"]), "1.0.0-1")
  assert.equal(folderVersion("v1.0.0", "1.0.0", null, ["1.0.0", "1.0.0-1"]), "1.0.0-2")
  assert.equal(folderVersion("2.0.0", "1.0.0", "1.0.1", ["1.0.0"]), "2.0.0")
  assert.equal(folderVersion("1.0.0-rc1", "1.0.0-rc1", null, []), "1.0.0-rc1-1")
  assert.equal(folderVersion("1.0.0-rc1", "1.0.0-rc1-1", null, []), "1.0.0-rc1-2")
  assert.equal(folderVersion("1.0.0", "1.0.0-1", null, []), "1.0.0-2")
  assert.equal(folderVersion("1.0.0+build", "1.0.0+build", null, []), "1.0.0-1+build")
  assert.equal(folderVersion(null, "release-one", null, []), "")
})
