import assert from "node:assert/strict"
import test from "node:test"
import { viseAsset, viseAssetKey } from "../../../src/lib/vise.ts"

const asset = (name) => ({ id: name.length, name, supported: true })

test("VISE prefers the Windows release asset and remembers explicit version-independent selections", () => {
  const windows = asset("VISE v2.0.0 for Windows.zip")
  const linux = asset("VISE v2.0.0 for Linux.zip")
  const custom = asset("VISE v2.0.0 custom Windows.zip")
  assert.equal(viseAsset({ assets: [linux, windows, custom] }, null), windows)
  assert.equal(viseAssetKey(custom.name), "vise {version} custom windows.zip")
  assert.equal(viseAssetKey("VISE-v2.0.0-custom-Windows.zip"), "vise-{version}-custom-windows.zip")
  assert.equal(viseAsset({ assets: [windows, custom] }, "vise {version} custom windows.zip"), custom)
  assert.equal(viseAsset({ assets: [asset("VISE-Runner-Bundle-2.0.0-windows-x64.zip")] }, null).name, "VISE-Runner-Bundle-2.0.0-windows-x64.zip")
  assert.equal(viseAsset({ assets: [linux] }, null), undefined)
})
