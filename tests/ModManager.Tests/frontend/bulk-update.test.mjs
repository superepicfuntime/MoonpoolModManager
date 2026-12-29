import assert from "node:assert/strict"
import test from "node:test"
import { stageUpdates } from "../../../src/lib/bulk-update.ts"

const asset = (id, supported = true) => ({ id, name: `${id}.zip`, supported })
const target = (id, assets = [asset(1)]) => ({ mod: { id, name: id, version: "1.0.0" }, update: { repository: `owner/${id}`, release: { tag: "v1.1.0", assets } } })
const file = (path, destination, extra = {}) => ({ path, destination, metadata: false, optional: false, ...extra })

test("update all stages every selected mod with its earlier choices and reports the ones that need review", async () => {
  const files = {
    first: [file("a.asi", "plugins/a.asi"), file("b.asi", null), file("c.asi", "plugins/c.asi"), file("readme.txt", null, { optional: true })],
    unknown: [file("new.dll", null)],
    last: [file("z.asi", "plugins/z.asi")],
  }
  const staged = []
  const discarded = []
  const reports = {}
  const count = await stageUpdates([target("first"), target("several", [asset(1), asset(2)]), target("unknown"), target("offline"), target("last")], {
    download: async (repository) => { if (repository === "owner/offline") throw new Error("no connection"); return repository.split("/")[1] },
    inspect: async (path) => ({ token: path, version: path === "first" ? "1.1.0-VISE" : null, files: files[path], dependencies: [] }),
    inspectLoader: async () => { throw new Error("not a loader") },
    decisions: async (id) => id === "first" ? { "b.asi": { destination: "mods/b.asi", exclude: false, configOverride: true }, "c.asi": { destination: null, exclude: true } } : {},
    stage: async (request) => { staged.push(request); return { id: request.id, version: request.version } },
    discard: async (token) => { discarded.push(token) },
  }, (id, progress) => { reports[id] = progress })

  assert.equal(count, 2)
  assert.deepEqual(staged.map((request) => [request.id, request.version]), [["first", "1.1.0"], ["last", "1.1.0"]])
  assert.deepEqual(staged[0].destinations, [
    { path: "a.asi", destination: "plugins/a.asi", exclude: false },
    { path: "b.asi", destination: "mods/b.asi", exclude: false, configOverride: true },
    { path: "c.asi", destination: null, exclude: true },
    { path: "readme.txt", destination: null, exclude: false },
  ])
  assert.deepEqual(discarded, ["unknown"])
  assert.match(reports.several.detail, /several packages/)
  assert.match(reports.unknown.detail, /new\.dll/)
  assert.deepEqual(reports.offline, { status: "failed", detail: "no connection" })
  assert.equal(reports.last.status, "staged")
})

test("metadata changes require review and absent metadata preserves previous dependencies", async () => {
  const staged = []
  const discarded = []
  const operations = {
    download: async () => "archive",
    inspect: async () => ({ token: "token", version: "1.1.0", files: [], dependencies: [], metadata: { dependencies: [{ id: "new", range: null }] } }),
    inspectLoader: async () => { throw new Error("not a loader") },
    decisions: async () => ({}),
    previous: async () => ({ dependencies: [{ id: "old", range: null }], exclusions: [] }),
    stage: async (request) => { staged.push(request); return { id: request.id, version: request.version } },
    discard: async (token) => { discarded.push(token) },
  }
  assert.equal(await stageUpdates([target("first")], operations, () => {}), 0)
  assert.deepEqual(discarded, ["token"])
  operations.inspect = async () => ({ token: "token2", version: "1.1.0", files: [], dependencies: [], metadata: null })
  assert.equal(await stageUpdates([target("first")], operations, () => {}), 1)
  assert.deepEqual(staged[0].dependencies, [{ id: "old", range: null }])
})
