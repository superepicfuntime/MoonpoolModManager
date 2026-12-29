import assert from "node:assert/strict"
import test from "node:test"
import { dependencyBounds, dependencyRange } from "../../../src/lib/dependencies.ts"

test("dependency minimum and maximum fields preserve inclusive and exclusive ranges", () => {
  assert.deepEqual(dependencyBounds(">=1.0.0, <2.0.0"), { minimum: "1.0.0", maximum: "2.0.0", minOperator: ">=", maxOperator: "<", advanced: false })
  assert.equal(dependencyRange("1.0.0", "2.0.0", ">=", "<"), ">=1.0.0, <2.0.0")
  assert.equal(dependencyBounds("^1.0.0").advanced, true)
  assert.equal(dependencyBounds("=1.0.0").advanced, true)
})
