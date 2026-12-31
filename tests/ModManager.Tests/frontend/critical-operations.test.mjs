import assert from "node:assert/strict"
import test from "node:test"
import { beginCriticalOperation, isCriticalCommand, isCriticalOperationActive, subscribeCriticalOperations } from "../../../src/lib/critical-operations.ts"

test("critical operations track overlapping mutations and notify only on transitions", () => {
  const changes = []
  const unsubscribe = subscribeCriticalOperations((active) => changes.push(active))
  const first = beginCriticalOperation()
  const second = beginCriticalOperation()
  assert.equal(isCriticalOperationActive(), true)
  first()
  first()
  assert.equal(isCriticalOperationActive(), true)
  second()
  assert.equal(isCriticalOperationActive(), false)
  assert.deepEqual(changes, [false, true, false])
  unsubscribe()
})

test("critical commands include mutations but not discovery or update checks", () => {
  for (const name of ["stage_import", "rollback_mods", "switch_profile", "save_mod_setting", "reset_staging", "remove_mod"]) assert.equal(isCriticalCommand(name), true, name)
  for (const name of ["discover_mods", "check_mod_updates", "get_game_launch", "list_mods", "plan_deployment", "download_git"]) assert.equal(isCriticalCommand(name), false, name)
})
