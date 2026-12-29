import assert from "node:assert/strict"
import test from "node:test"
import { notificationSummary } from "../../../src/lib/notification-summary.ts"

test("notifications keep short messages and summarize long or multiple errors", () => {
  assert.equal(notificationSummary("Folders saved."), "Folders saved.")
  assert.equal(notificationSummary("Off Mod: file in use; Base Mod: missing"), "Off Mod: file in use (+1 more)")
  assert.equal(notificationSummary("A".repeat(80)), `${"A".repeat(63)}…`)
  assert.equal(notificationSummary("Applied Base Mod 2.0.0. Hard links: 1; copies: 0; symbolic links: 0; removed: 0."), "Applied Base Mod 2.0.0.")
})
