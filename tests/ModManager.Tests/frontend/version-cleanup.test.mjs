import assert from "node:assert/strict"
import test from "node:test"
import { removableVersions, removeOldVersions } from "../../../src/lib/version-cleanup.ts"

test("old versions preserve the selected and every enabled version without relying on version order", () => {
  assert.deepEqual(removableVersions([
    { version: "3", status: "staged" },
    { version: "2", status: "enabled" },
    { version: "1", status: "disabled" },
    { version: "0", status: "staged" },
  ], "1"), ["3", "0"])
  assert.deepEqual(removableVersions([{ version: "1", status: "enabled" }], "1"), [])
  assert.deepEqual(removableVersions([{ version: "1", status: "enabled" }, { version: "2", status: "enabled" }], "2"), [])
})

test("old version removal confirms each backend operation and continues after a failure", async () => {
  const calls = []
  const failures = await removeOldVersions("sample", ["old", "broken", "older"], async (...args) => {
    calls.push(args)
    if (args[1] === "broken") throw new Error("cannot remove")
  })
  assert.deepEqual(calls, [["sample", "old", true], ["sample", "broken", true], ["sample", "older", true]])
  assert.deepEqual(failures, [{ version: "broken", error: "cannot remove" }])
})
