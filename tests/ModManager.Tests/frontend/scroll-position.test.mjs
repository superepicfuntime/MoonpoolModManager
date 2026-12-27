import assert from "node:assert/strict"
import test from "node:test"
import { horizontalScrollState } from "../../../src/lib/scroll-position.ts"

test("horizontal hints appear only when content exceeds the viewport", () => {
  assert.deepEqual(horizontalScrollState(700, 700, 0), { overflow: false, left: false, right: false })
  assert.deepEqual(horizontalScrollState(700, 701, 0), { overflow: false, left: false, right: false })
  assert.deepEqual(horizontalScrollState(700, 950, 0), { overflow: true, left: false, right: true })
})

test("horizontal hints track both ends and the middle of a scroll area", () => {
  assert.deepEqual(horizontalScrollState(700, 950, 100), { overflow: true, left: true, right: true })
  assert.deepEqual(horizontalScrollState(700, 950, 249), { overflow: true, left: true, right: false })
  assert.deepEqual(horizontalScrollState(700, 950, 300), { overflow: true, left: true, right: false })
})
