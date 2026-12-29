import assert from "node:assert/strict"
import test from "node:test"
import { latestError, readErrorCursor, unreadErrors } from "../../../src/lib/error-attention.ts"
import { errorGuidance } from "../../../src/lib/error-guidance.ts"

test("error attention tracks the latest occurrence and survives stored cursor parsing", () => {
  const errors = [{ id: 1, lastSeenAt: "2026-01-01" }, { id: 2, lastSeenAt: "2026-01-02" }, { id: 3, lastSeenAt: "2026-01-02" }]
  assert.deepEqual(latestError(errors), { id: 3, lastSeenAt: "2026-01-02" })
  assert.equal(unreadErrors(errors, { id: 2, lastSeenAt: "2026-01-02" }), 1)
  assert.equal(unreadErrors(errors, { id: 3, lastSeenAt: "2026-01-02" }), 0)
  assert.equal(readErrorCursor("invalid"), null)
  assert.deepEqual(readErrorCursor('{"id":3,"lastSeenAt":"2026-01-02"}'), { id: 3, lastSeenAt: "2026-01-02" })
})

test("error guidance offers specific next steps and a safe generic fallback", () => {
  assert.ok(errorGuidance("Library", "staged file changed").some((step) => step.includes("Review / reset staging")))
  assert.ok(errorGuidance("Settings", "game folder does not exist").some((step) => step.includes("Settings")))
  assert.ok(errorGuidance("Application", "unexpected failure").some((step) => step.includes("logs folder")))
})
