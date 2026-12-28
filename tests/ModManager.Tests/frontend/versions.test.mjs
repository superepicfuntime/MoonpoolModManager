import assert from "node:assert/strict"
import test from "node:test"
import { importVersion } from "../../../src/lib/versions.ts"

test("linked semantic versions beat package suffixes without losing prereleases", () => {
  assert.equal(importVersion("4.0.0-VISE", "v4.0.0"), "4.0.0")
  assert.equal(importVersion("4.0.0-rc2-VISE", "v4.0.0-rc2"), "4.0.0-rc2")
  assert.equal(importVersion("4.0.0-rc2", "v4.0.0"), "4.0.0")
  assert.equal(importVersion("1.0.0", "release-one"), "1.0.0")
  assert.equal(importVersion(null, "release-one"), "release-one")
})
