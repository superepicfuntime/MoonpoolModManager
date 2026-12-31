import assert from "node:assert/strict"
import test from "node:test"
import { automaticConfig, configFile, isManifest, isViseRuntimeData } from "../../../src/lib/config-files.ts"

test("automatic config detection includes RV Life and excludes documentation and manifests", () => {
  assert.equal(automaticConfig("scripts/rv_config.txt"), true)
  assert.equal(automaticConfig("plugins\\mod-settings.txt"), true)
  assert.equal(automaticConfig("docs/configuration.txt"), false)
  assert.equal(automaticConfig("plugins/config-example.txt"), false)
  assert.equal(automaticConfig("plugins/rv_config.lua"), false)
  assert.equal(automaticConfig("plugins/foo.ini"), true)
  assert.equal(isManifest("mods/scripts/foo/manifest.ini"), true)
  assert.equal(isManifest("packages/foo/vise.mod.json"), true)
  assert.equal(automaticConfig("scripts/.data/sample/settings.json"), false)
  assert.equal(automaticConfig("bin\\scripts\\.data\\sample.ini"), false)
  assert.equal(automaticConfig("scripts/.data-other/sample.ini"), true)
  assert.equal(isViseRuntimeData("scripts/.data/sample.ini"), true)
})

test("manual overrides can mark arbitrary files or opt out of automatic configuration", () => {
  assert.equal(configFile("plugins/data.bin", true), true)
  assert.equal(configFile("plugins/foo.ini", false), false)
  assert.equal(configFile("plugins/foo.ini", null), true)
  assert.equal(configFile("scripts/.data/sample.ini", true), false)
})
