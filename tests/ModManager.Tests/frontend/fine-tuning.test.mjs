import assert from "node:assert/strict"
import test from "node:test"
import { clearImportFiles, directoryOverride, importDirectories, importDirectoryState, importFileExcluded, setImportDirectory, visibleImportFile } from "../../../src/lib/import-exclusions.ts"
import { preferredReleaseAsset } from "../../../src/lib/release-selection.ts"

const file = (path, autoExcluded = false) => ({ path, autoExcluded })

test("automatic directory exclusions are visible and can be overridden", () => {
  const files = [file("docs/readme.md", true), file("docs/nested/guide.md", true), file("plugins/mod.asi")]
  assert.deepEqual(importDirectories(files), ["docs", "docs/nested", "plugins"])
  assert.equal(importDirectoryState("docs", files, {}, {}).checked, true)
  assert.equal(importDirectoryState("docs", files, {}, {}).automatic, true)
  const overrides = setImportDirectory({}, "docs", false)
  assert.equal(importFileExcluded(files[0], {}, overrides), false)
  assert.equal(importDirectoryState("docs", files, {}, overrides).overridden, true)
  assert.equal(importDirectoryState("docs/nested", files, {}, overrides).checked, false)
})

test("excluding a directory selects nested folders and permits a child override", () => {
  const files = [file("plugins/a.asi"), file("plugins/nested/b.asi")]
  const overrides = setImportDirectory({ "plugins/nested": false }, "plugins", true)
  assert.equal(importFileExcluded(files[0], {}, overrides), true)
  assert.equal(importFileExcluded(files[1], {}, overrides), true)
  const nested = setImportDirectory(overrides, "plugins/nested", false)
  assert.equal(directoryOverride("plugins/nested/b.asi", nested), false)
  assert.equal(importDirectoryState("plugins", files, {}, nested).mixed, true)
  assert.deepEqual(clearImportFiles({ "plugins/nested/b.asi": false, "other/file": true }, "plugins"), { "other/file": true })
})

test("automatic files are hidden by default but explicit overrides remain visible", () => {
  const automatic = { path: "docs/readme.md", automatic: true, autoExcluded: true, optional: true }
  assert.deepEqual(importDirectories([automatic, file("plugins/a.asi")]), ["plugins"])
  assert.equal(visibleImportFile(automatic, false, false, {}, {}), false)
  assert.equal(visibleImportFile(automatic, true, false, {}, {}), false)
  assert.equal(visibleImportFile(automatic, false, true, {}, {}), true)
  assert.equal(visibleImportFile(automatic, true, true, {}, {}), true)
  assert.equal(visibleImportFile(automatic, false, false, { [automatic.path]: false }, {}), true)
})

test("a single supported release package is selected; multiple packages require selection", () => {
  const asset = (id, supported = true) => ({ id, supported })
  assert.equal(preferredReleaseAsset([asset(1), asset(2, false)], null).id, 1)
  assert.equal(preferredReleaseAsset([asset(1), asset(2)], null), undefined)
  assert.equal(preferredReleaseAsset([asset(1), asset(2)], 2).id, 2)
  assert.equal(preferredReleaseAsset([asset(1), asset(2, false)], 2).id, 1)
})
