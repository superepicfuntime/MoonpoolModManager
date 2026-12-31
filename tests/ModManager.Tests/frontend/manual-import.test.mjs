import assert from "node:assert/strict"
import test from "node:test"
import { manualImportMod } from "../../../src/lib/manual-import.ts"

const mod = (id, name, repository = null, sourceUrl = null) => ({ id, name, repository, sourceUrl })
const inspection = (id, name) => ({ id, name })

test("manual imports match a checked source even when the archive identity differs", () => {
  const existing = mod("custom-id", "Existing Mod", null, "https://vise.website/mod/example/")
  assert.equal(manualImportMod(inspection("archive-id", "Archive Name"), [existing], { url: "https://vise.website/mod/example?ref=site" }), existing)
  assert.equal(manualImportMod(inspection("archive-id", "Archive Name"), [existing], { repository: "owner/repo" }), undefined)
})

test("manual imports reuse a unique exact ID or name without case or punctuation duplicates", () => {
  const existing = mod("my-mod", "Existing Mod")
  assert.equal(manualImportMod(inspection("MY-MOD", "Other"), [existing]), existing)
  assert.equal(manualImportMod(inspection("different", "Existing-Mod"), [existing]), existing)
  assert.equal(manualImportMod(inspection("different", "Existing-Mod"), [existing, mod("another", "Existing Mod")]), undefined)
  assert.equal(manualImportMod(inspection(null, null), [existing]), undefined)
})
