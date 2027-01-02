import assert from "node:assert/strict"
import test from "node:test"
import { coalesce } from "../../../src/lib/coalesce.ts"

test("overlapping calls share one follow-up run that starts after the current run", async () => {
  const releases = []
  const run = coalesce(() => new Promise((resolve, reject) => releases.push({ resolve, reject })))
  const first = run()
  const second = run()
  assert.equal(run(), second)
  assert.equal(releases.length, 1)
  releases[0].reject(new Error("scan failed"))
  await assert.rejects(first, /scan failed/)
  await new Promise((resolve) => setImmediate(resolve))
  assert.equal(releases.length, 2)
  releases[1].resolve()
  await second
  void run()
  assert.equal(releases.length, 3)
})

test("shared focus checks join in-flight work without queuing redundant scans", async () => {
  const releases = []
  const run = coalesce(() => new Promise((resolve) => releases.push(resolve)))
  const first = run()
  assert.equal(run(false), first)
  assert.equal(run(false), first)
  assert.equal(releases.length, 1)
  const followUp = run()
  assert.equal(run(false), followUp)
  releases[0]()
  await first
  await new Promise((resolve) => setImmediate(resolve))
  assert.equal(releases.length, 2)
  releases[1]()
  await followUp
})
