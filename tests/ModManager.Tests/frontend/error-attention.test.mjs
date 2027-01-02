import assert from "node:assert/strict"
import test from "node:test"
import { latestError, readErrorCursor, unreadErrors } from "../../../src/lib/error-attention.ts"
import { errorGuidance } from "../../../src/lib/error-guidance.ts"
import { minorError } from "../../../src/lib/errors.ts"
import { repositoryFromSource, unsupportedUpdate } from "../../../src/lib/github.ts"

test("error attention tracks the latest occurrence and survives stored cursor parsing", () => {
  const errors = [{ id: 1, lastSeenAt: "2026-01-01" }, { id: 2, lastSeenAt: "2026-01-02" }, { id: 3, lastSeenAt: "2026-01-02" }]
  assert.deepEqual(latestError(errors), { id: 3, lastSeenAt: "2026-01-02" })
  assert.equal(unreadErrors(errors, { id: 2, lastSeenAt: "2026-01-02" }), 1)
  assert.equal(unreadErrors(errors, { id: 3, lastSeenAt: "2026-01-02" }), 0)
  assert.equal(readErrorCursor("invalid"), null)
  assert.deepEqual(readErrorCursor('{"id":3,"lastSeenAt":"2026-01-02"}'), { id: 3, lastSeenAt: "2026-01-02" })
})

test("minor errors remain in history but do not flag unread Activity", () => {
  const errors = [{ id: 1, lastSeenAt: "2026-01-01", minor: false }, { id: 2, lastSeenAt: "2026-01-02", minor: true }]
  assert.equal(unreadErrors(errors, null), 1)
  assert.equal(unreadErrors(errors, { id: 1, lastSeenAt: "2026-01-01" }), 0)
  assert.equal(latestError(errors).id, 2)
  assert.equal(minorError("Invalid dependency range"), true)
  assert.equal(minorError("Could not access game folder: permission denied"), false)
  assert.equal(minorError("Staged file not found"), false)
})

test("error guidance offers specific next steps and a safe generic fallback", () => {
  assert.ok(errorGuidance("Updates", "https://libertycity.net/example does not list a mod version").some((step) => step.includes("Git repository")))
  assert.ok(errorGuidance("Add Mod", "https://gta6-mods.fr/example returned 404 Not Found").some((step) => step.includes("source URL")))
  assert.ok(errorGuidance("Library", "staged file changed").some((step) => step.includes("Review / reset staging")))
  assert.ok(errorGuidance("Settings", "game folder does not exist").some((step) => step.includes("Settings")))
  assert.ok(errorGuidance("Application", "unexpected failure").some((step) => step.includes("logs folder")))
})

test("known source trouble is quiet and Git manual URLs are recognized", () => {
  for (const text of ["403 Forbidden","429 Too Many Requests","503 Service Unavailable","browser interaction","Cloudflare","does not list a mod version"]) assert.equal(unsupportedUpdate(text),true,text)
  assert.equal(unsupportedUpdate("404 Not Found"),false)
  assert.equal(repositoryFromSource("https://github.com/owner/repo/releases/latest?ref=mod"),"owner/repo")
  assert.equal(repositoryFromSource("https://gitlab.com/group/sub/repo/-/releases"),"https://gitlab.com/group/sub/repo")
  assert.equal(repositoryFromSource("https://example.com/owner/repo"),null)
})
