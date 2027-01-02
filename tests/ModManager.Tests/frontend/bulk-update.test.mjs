import assert from "node:assert/strict"
import test from "node:test"
import { stageUpdates } from "../../../src/lib/bulk-update.ts"
import { releaseAssetSource } from "../../../src/lib/pending-import.ts"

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

test("updates with only existing files stage without review and new files need a decision", async () => {
  const staged = []
  const previous = { dependencies: [], exclusions: [], destinations: [{ path: "existing.asi", destination: "plugins/custom.asi" }] }
  let files = [file("existing.asi", "plugins/existing.asi")]
  const operations = {
    download: async () => "archive", inspect: async () => ({ token: "token", files, dependencies: [] }), inspectLoader: async () => { throw new Error("not loader") },
    decisions: async () => ({ "existing.asi": { destination: "plugins/custom.asi", exclude: false } }), previous: async () => previous,
    stage: async (request) => { staged.push(request); return { id: request.id, version: request.version } }, discard: async () => {},
  }
  assert.equal(await stageUpdates([target("first")], operations, () => {}), 1)
  assert.equal(staged[0].destinations[0].destination, "plugins/custom.asi")
  files = [...files, file("new.asi", "plugins/new.asi")]
  assert.equal(await stageUpdates([target("first")], operations, () => {}), 0)
  assert.equal(staged.length, 1)
})

test("post-stage deployment failures preserve a staged update and continue with other mods", async () => {
  const reports = {}
  const operations = { download: async () => "archive", inspect: async () => ({ token: "token", files: [], dependencies: [] }), inspectLoader: async () => { throw new Error("not loader") }, decisions: async () => ({}), stage: async (request) => ({ id: request.id, version: request.version }), discard: async () => {} }
  const count = await stageUpdates([target("first"), target("second")], operations, (id, progress) => { reports[id] = progress }, async (mod) => { if (mod.id === "first") throw new Error("disk full"); return "deployed" })
  assert.equal(count, 2)
  assert.equal(reports.first.status, "staged")
  assert.match(reports.first.detail, /deployment failed: disk full/)
  assert.equal(reports.second.detail, "Deployed 1.1.0")
})

test("disabled updates are reported as disabled rather than staged", async () => {
  const reports = {}
  const operations = { download: async () => "archive", inspect: async () => ({ token: "token", files: [], dependencies: [] }), inspectLoader: async () => { throw new Error("not loader") }, decisions: async () => ({}), stage: async (request) => ({ id: request.id, version: request.version, status: "disabled" }), discard: async () => {} }
  const disabled = { ...target("disabled"), mod: { ...target("disabled").mod, status: "disabled" } }
  assert.equal(await stageUpdates([disabled], operations, (id, progress) => { reports[id] = progress }, async () => "staged"), 1)
  assert.deepEqual(reports.disabled, { status: "staged", detail: "Updated 1.1.0; remains disabled" })
})

test("folder updates reuse known files and route native releases to standalone inspection", async () => {
  const calls = []
  const operations = {
    download: async () => "native.asi", inspect: async () => { throw new Error("wrong inspector") },
    inspectSource: async (path, source) => { calls.push([path, source]); return { token: "token", files: [file("folder.asi", "plugins/folder.asi")], dependencies: [] } },
    inspectFolder: async (path) => { calls.push([path, "folder"]); return { token: "token", files: [file("folder.asi", "plugins/folder.asi")], dependencies: [] } },
    inspectLoader: async () => { throw new Error("not loader") }, decisions: async () => ({}), previous: async () => ({ dependencies: [], exclusions: [], destinations: [{ path: "folder.asi", destination: "plugins/folder.asi" }] }),
    stage: async (request) => { calls.push([request.version, request.id]); return { id: request.id, version: request.version } }, discard: async () => {}, versions: async () => ["1.0.0"],
  }
  const folder = { path: "D:\\mods\\folder", changed: ["folder.asi"], added: [], removed: [], suggestedVersion: "1.0.0-1", error: null }
  assert.equal(await stageUpdates([{ ...target("folder"), folder }], operations, () => {}), 1)
  assert.deepEqual(calls.slice(0, 2), [["D:\\mods\\folder", "folder"], ["1.0.0-1", "folder"]])
  assert.equal(releaseAssetSource("mod.ASI"), "standalone")
  assert.equal(releaseAssetSource("mod.zip"), "archive")
  const native = { ...target("native"), update: { repository: "owner/native", release: { tag: "v1.1.0", assets: [{ id: 1, name: "native.asi", supported: true }] } } }
  assert.equal(await stageUpdates([native], operations, () => {}), 1)
  assert.deepEqual(calls[2], ["native.asi", "standalone"])
})
