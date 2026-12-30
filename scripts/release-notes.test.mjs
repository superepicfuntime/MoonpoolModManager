import assert from "node:assert/strict"
import { spawnSync } from "node:child_process"
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { fileURLToPath } from "node:url"
import test from "node:test"

const script = fileURLToPath(new URL("./release-notes.mjs", import.meta.url))

test("release notes omit status comments but preserve version notes and order", (context) => {
  const directory = mkdtempSync(join(tmpdir(), "moonpool-release-notes-"))
  context.after(() => rmSync(directory, { recursive: true, force: true }))
  mkdirSync(join(directory, "scripts"))
  mkdirSync(join(directory, "src-tauri"))
  copyFileSync(script, join(directory, "scripts", "release-notes.mjs"))
  writeFileSync(join(directory, "package.json"), JSON.stringify({ version: "1.2.3" }))
  writeFileSync(join(directory, "src-tauri", "tauri.conf.json"), JSON.stringify({ version: "1.2.3" }))
  writeFileSync(join(directory, "src-tauri", "Cargo.toml"), "[package]\nversion = \"1.2.3\"\n")
  writeFileSync(join(directory, "CHANGELOG.md"), [
    "# Changelog",
    "",
    "## 1.2.3",
    "",
    "<!-- Release status: Unreleased; current working version. -->",
    "",
    "- Current notes.",
    "",
    "## 1.2.2",
    "",
    "- Older notes.",
    "",
  ].join("\n"))

  const output = join(directory, "notes.md")
  const result = spawnSync(process.execPath, [join(directory, "scripts", "release-notes.mjs"), "v1.2.3", output], { encoding: "utf8" })
  assert.equal(result.status, 0, result.stderr)
  const notes = readFileSync(output, "utf8")
  assert.ok(notes.startsWith("- Current notes.\n\n## Download"))
  assert.doesNotMatch(notes, /Release status|Older notes/)
})

test("release notes still reject a missing version section", (context) => {
  const directory = mkdtempSync(join(tmpdir(), "moonpool-release-notes-"))
  context.after(() => rmSync(directory, { recursive: true, force: true }))
  mkdirSync(join(directory, "scripts"))
  mkdirSync(join(directory, "src-tauri"))
  copyFileSync(script, join(directory, "scripts", "release-notes.mjs"))
  writeFileSync(join(directory, "package.json"), JSON.stringify({ version: "1.2.3" }))
  writeFileSync(join(directory, "src-tauri", "tauri.conf.json"), JSON.stringify({ version: "1.2.3" }))
  writeFileSync(join(directory, "src-tauri", "Cargo.toml"), "[package]\nversion = \"1.2.3\"\n")
  writeFileSync(join(directory, "CHANGELOG.md"), "# Changelog\n\n## 1.2.2\n\n- Older notes.\n")

  const result = spawnSync(process.execPath, [join(directory, "scripts", "release-notes.mjs"), "v1.2.3"], { encoding: "utf8" })
  assert.notEqual(result.status, 0)
  assert.match(result.stderr, /CHANGELOG\.md has no notes for 1\.2\.3/)
})
