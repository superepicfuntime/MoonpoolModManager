import assert from "node:assert/strict"
import test from "node:test"
import { configTokens } from "../../../src/lib/config-syntax.ts"

const kinds = (path, text) => configTokens(path, text).filter((token) => token.kind !== "plain")

test("configuration highlighting preserves exact text and colors common formats", () => {
  for (const [path, text] of [
    ["mod.ini", "[General]\r\nenabled=true ; comment\r\ncount=12"],
    ["mod.toml", '[general]\nvalue = "text"\n# comment'],
    ["mod.yaml", "enabled: true\n# comment"],
    ["mod.json", '{"enabled":true,"count":12}'],
    ["mod.xml", "<root>\n<!-- comment\ncontinued -->\n<value>text</value></root>"],
    ["mod.lua", "enabled = true"],
  ]) assert.equal(configTokens(path, text).map((token) => token.text).join(""), text)
  assert.deepEqual(kinds("mod.ini", "[General]\nenabled=true ; comment").map((token) => [token.kind, token.text]), [["section", "[General]"], ["key", "enabled"], ["punctuation", "="], ["boolean", "true"], ["comment", "; comment"]])
  assert.deepEqual(kinds("mod.json", '{"enabled":true,"count":12}').map((token) => token.kind), ["punctuation", "key", "punctuation", "boolean", "punctuation", "key", "punctuation", "number", "punctuation"])
  assert.deepEqual(kinds("mod.xml", "<!-- comment\ncontinued -->").map((token) => token.kind), ["comment", "comment", "comment"])
  assert.deepEqual(kinds("mod.lua", "enabled = true"), [])
})

test("comments do not consume quoted strings and YAML keys remain distinct", () => {
  assert.deepEqual(kinds("mod.yaml", 'name: "value # literal" # note').map((token) => [token.kind, token.text]), [["key", "name"], ["punctuation", ":"], ["string", '"value # literal"'], ["comment", "# note"]])
})
