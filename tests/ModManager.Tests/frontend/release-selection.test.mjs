import assert from "node:assert/strict"
import test from "node:test"
import { preferredReleaseAsset, releaseAssetKey } from "../../../src/lib/release-selection.ts"

const asset = (id, name) => ({ id, name, supported: true })

test("explicit asset selection matches across versions without losing platform suffixes", () => {
  assert.equal(releaseAssetKey("Mod-v1.2.3-win64.zip"), "mod-{version}-win64.zip")
  assert.equal(releaseAssetKey("Mod-2.0.0-rc1-win64.zip"), "mod-{version}-win64.zip")
  assert.notEqual(releaseAssetKey("Mod-v1.2.3-linux.zip"), releaseAssetKey("Mod-v1.2.3-win64.zip"))
  const assets = [asset(1, "Mod-v2.0.0-linux.zip"), asset(2, "Mod-v2.0.0-win64.zip")]
  assert.equal(preferredReleaseAsset(assets, null, "mod-{version}-win64.zip").id, 2)
  assert.equal(preferredReleaseAsset(assets, 1, "mod-{version}-win64.zip").id, 1)
  assert.equal(preferredReleaseAsset(assets, null), undefined)
  assert.equal(preferredReleaseAsset([assets[0]], null).id, 1)
})
