import assert from "node:assert/strict"
import test from "node:test"
import { changelogInline, parseChangelog } from "../../../src/lib/changelog.ts"

test("changelog parses versions, grouped bullets, and historical status without introductory links", () => {
  const versions = parseChangelog("# Changelog\n[All releases](https://example.com)\n\n## 2.0.0\n\n- First item\n  continues here.\n- Second item\n\nMore details.\n\n### Fixed\n\n- A fix\n\n## 1.0.0\n<!-- Release status: Draft release; not published. -->\n\n- Earlier")
  assert.deepEqual(versions, [
    { version: "2.0.0", status: null, sections: [
      { title: null, entries: [{ kind: "item", text: "First item continues here." }, { kind: "item", text: "Second item" }, { kind: "text", text: "More details." }] },
      { title: "Fixed", entries: [{ kind: "item", text: "A fix" }] },
    ] },
    { version: "1.0.0", status: "Draft release; not published.", sections: [{ title: null, entries: [{ kind: "item", text: "Earlier" }] }] },
  ])
})

test("changelog inline formatting distinguishes code, bold text, and plain text", () => {
  assert.deepEqual(changelogInline("Use **Mod settings** and `plugins/`."),
    [{ kind: "text", text: "Use " }, { kind: "bold", text: "Mod settings" }, { kind: "text", text: " and " }, { kind: "code", text: "plugins/" }, { kind: "text", text: "." }])
})
