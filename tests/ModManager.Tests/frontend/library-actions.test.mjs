import assert from "node:assert/strict"
import test from "node:test"
import { deploySelectedMods, deploymentActionLabel, enablePlanned, orderDeployments, runDisableAll } from "../../../src/lib/library-actions.ts"
import { conflictGuidance } from "../../../src/lib/conflict-guidance.ts"
import { conflictGroups, ownershipGroups } from "../../../src/lib/deployment.ts"

const deployment = (id, warnings = []) => ({ mod: { id }, plan: { warnings: warnings.map((id) => ({ id })) } })

test("conflicts are grouped by mod and retain individual destinations", () => {
  const files = [{ owner: "a", status: "other_mod", destination: "first" }, { owner: "a", status: "resolved", destination: "second" }, { owner: "b", status: "other_mod", destination: "third" }, { owner: "a", status: "ready", destination: "fourth" }]
  assert.deepEqual(conflictGroups(files).map((group) => [group.owner, group.files.map((file) => file.destination)]), [["a", ["first", "second"]], ["b", ["third"]]])
  const claim = (modId, name) => ({ modId, name })
  const ownership = [{ owner: claim("a", "A"), claimants: [claim("a", "A"), claim("b", "B")] }, { owner: claim("a", "A"), claimants: [claim("a", "A"), claim("b", "B")] }]
  assert.deepEqual(ownershipGroups(ownership).map((group) => [group.key, group.label, group.conflicts.length]), [["a", "A vs B", 2]])
})

test("conflict guidance preserves explicit choices and never defaults to replacement", () => {
  const file = (status) => ({ status, detail: "test", excluded: status === "excluded", remove: status === "excluded" })
  assert.deepEqual(conflictGuidance(file("unowned")).options.map((option) => option.value), ["skip", "backup_replace"])
  assert.deepEqual(conflictGuidance(file("edited")).options.map((option) => option.value), ["keep", "backup_replace", "skip"])
  assert.deepEqual(conflictGuidance(file("other_mod"), "New Mod", "Old Mod").options.map((option) => [option.value, option.label]), [["skip", "Use Old Mod"], ["backup_replace", "Use New Mod"]])
  assert.deepEqual(conflictGuidance(file("excluded")).options.map((option) => option.value), ["skip", "remove_excluded"])
  assert.deepEqual(conflictGuidance(file("unsafe")).options, [])
  assert.equal(conflictGuidance(file("ready")), null)
})

test("disabled mods offer Enable while other mods offer Deploy", () => {
  assert.equal(deploymentActionLabel("disabled"), "Enable")
  assert.equal(deploymentActionLabel("staged"), "Deploy")
  assert.equal(deploymentActionLabel("enabled"), "Deploy")
})

test("bulk deployment orders selected dependencies first, skips unselected and handles cycles", () => {
  const items = [deployment("addon", ["base", "missing"]), deployment("base"), deployment("other"), deployment("cycle-a", ["cycle-b"]), deployment("cycle-b", ["cycle-a"])]
  assert.deepEqual(orderDeployments(items, { addon: true, base: true, "cycle-a": true, "cycle-b": true }).map((item) => item.mod.id), ["base", "addon", "cycle-b", "cycle-a"])
  assert.deepEqual(orderDeployments(items, { addon: true }).map((item) => item.mod.id), ["addon"])
  assert.deepEqual(orderDeployments([...items, { mod: { id: "failed" } }], { failed: true }), [])
})

test("enable all follows dependencies and continues past conflicts and failures", async () => {
  const items = [deployment("addon", ["base"]), deployment("base"), deployment("conflict"), deployment("broken"), deployment("last")]
  const enabled = []
  const progress = []
  const result = await enablePlanned(items, async (item) => {
    if (item.mod.id === "broken") throw new Error("disk full")
    enabled.push(item.mod.id)
  }, (item) => item.mod.id === "conflict" ? "needs review" : null, (done, total) => progress.push([done, total]))
  assert.deepEqual(enabled, ["base", "addon", "last"])
  assert.deepEqual(result, { applied: 3, failures: [{ id: "conflict", error: "needs review" }, { id: "broken", error: "disk full" }] })
  assert.deepEqual(progress.at(-1), [4, 4])
})

test("disable all continues after failures and reports progress for every mod", () => {
  const progress = []
  const attempts = []
  return runDisableAll(["one", "two", "three"], async (id) => {
    attempts.push(id)
    if (id === "two") throw new Error("edited file")
  }, (done, total) => progress.push([done, total])).then((failures) => {
    assert.deepEqual(attempts, ["one", "two", "three"])
    assert.deepEqual(failures, [{ id: "two", error: "edited file" }])
    assert.deepEqual(progress, [[0, 3], [1, 3], [2, 3], [3, 3]])
  })

})

test("bulk deployment retains successful mods and retries only from the failed mod", async () => {
  const items = [{ mod: { id: "first" } }, { mod: { id: "second" } }, { mod: { id: "third" } }]
  const applied = {}
  const attempts = []
  const failure = await deploySelectedMods(items, applied, async (item) => { attempts.push(item.mod.id); if (item.mod.id === "second") throw new Error("conflict") }, (id) => { applied[id] = true })
  assert.deepEqual(failure, { id: "second", error: "conflict" })
  assert.deepEqual(applied, { first: true })
  assert.deepEqual(attempts, ["first", "second"])
  assert.equal(await deploySelectedMods(items, applied, async (item) => { attempts.push(item.mod.id) }, (id) => { applied[id] = true }), null)
  assert.deepEqual(attempts, ["first", "second", "second", "third"])
})
