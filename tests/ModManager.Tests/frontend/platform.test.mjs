import assert from "node:assert/strict"
import test from "node:test"
import { linuxAsset, runnerCompatibility, runnerName } from "../../../src/lib/platform.ts"
import { preferredReleaseAsset } from "../../../src/lib/release-selection.ts"

test("Linux assets are hidden while Windows and generic archives remain selectable", () => {
  for (const name of ["mod-linux.zip","mod-linux-x64.zip","mod.AppImage","mod.so","mod-ubuntu.zip"]) assert.equal(linuxAsset(name),true,name)
  for (const name of ["mod.zip","mod-win64.zip","mod-linux-windows.zip","mod-gnu.zip"]) assert.equal(linuxAsset(name),false,name)
  const assets=[{id:1,name:"mod-linux.zip",supported:true},{id:2,name:"mod-win64.zip",supported:true}]
  assert.equal(preferredReleaseAsset(assets,null)?.id,2)
})

test("runner compatibility distinguishes confirmed, unconfirmed, and unknown", () => {
  assert.equal(runnerName("E:\\GTA6\\lmb\\bin\\runner.exe"),"LMB")
  assert.equal(runnerName("D:\\game\\tequila-launcher.exe"),"Tequila")
  assert.equal(runnerCompatibility(["Tequila"],"D:\\game\\tequila-launcher.exe"),"Confirmed for Tequila")
  assert.equal(runnerCompatibility(["LARP"],"D:\\game\\tequila-launcher.exe"),"Not confirmed for Tequila; listed: LARP")
  assert.equal(runnerCompatibility([],"D:\\game\\tequila-launcher.exe"),"Runner compatibility not listed for Tequila")
})
