import assert from "node:assert/strict"
import test from "node:test"
import { resolvePendingImport } from "../../../src/lib/pending-import.ts"

test("an update asset is downloaded before inspection", async () => {
  const calls = []
  const result = await resolvePendingImport({ repository: "owner/repo", asset: { id: 7, name: "mod.zip" }, version: "2" }, {
    download: async (...args) => { calls.push(args); return "/download/mod.zip" },
    inspect: async (path) => { calls.push(path); return { token: "review" } },
    inspectLoader: async () => { throw new Error("not a loader") },
  })
  assert.deepEqual(calls, [["owner/repo", 7, "mod.zip"], "/download/mod.zip"])
  assert.equal(result.token, "review")
})

test("an existing download uses the loader inspector when requested", async () => {
  const result = await resolvePendingImport({ path: "/download/vise.zip", repository: "owner/repo", version: "2", loader: true }, {
    download: async () => { throw new Error("must not download twice") },
    inspect: async () => { throw new Error("not the loader inspector") },
    inspectLoader: async (path) => ({ token: path }),
  })
  assert.equal(result.token, "/download/vise.zip")
})

test("folder updates inspect the existing source folder without downloading", async () => {
  const result = await resolvePendingImport({ path: "/mods/sample", source: "folder", repository: "", version: "1.0.1" }, {
    download: async () => { throw new Error("must not download folder sources") },
    inspect: async () => { throw new Error("not an archive") },
    inspectLoader: async () => { throw new Error("not a loader") },
    inspectFolder: async (path) => ({ token: path }),
  })
  assert.equal(result.token, "/mods/sample")
})
