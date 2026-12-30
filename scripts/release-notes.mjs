// Usage: node scripts/release-notes.mjs v1.2.3 [output-file]
// Fails unless every manifest has the tagged version and the changelog covers it.
import { readFileSync, writeFileSync } from "node:fs"

const [tag = "", output] = process.argv.slice(2)
const version = tag.replace(/^v/, "")
const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8").replaceAll("\r\n", "\n")
const versions = {
  "package.json": JSON.parse(read("package.json")).version,
  "src-tauri/tauri.conf.json": JSON.parse(read("src-tauri/tauri.conf.json")).version,
  "src-tauri/Cargo.toml": read("src-tauri/Cargo.toml").match(/^version = "(.+)"$/m)?.[1],
}
for (const [file, found] of Object.entries(versions)) {
  if (found !== version) throw new Error(`${file} has version ${found}, but the tag is ${tag}`)
}

const notes = read("CHANGELOG.md")
  .split(/^## /m)
  .find((section) => section.startsWith(`${version}\n`))
  ?.slice(version.length)
  .replace(/^<!-- Release status:.* -->\n?/gm, "")
  .trim()
if (!notes) throw new Error(`CHANGELOG.md has no notes for ${version}`)

const text = `${notes}

## Download

Download **\`Moonpool.exe\`** and run it; there is nothing to install. Settings are stored in \`%APPDATA%\\moonpoolmodmanager\`, so you can move or replace the file without losing them. It needs 64-bit Windows 10 or 11 with the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/), which Windows 11 includes.

The app is not code-signed, so Windows SmartScreen may warn you when you open it. You can check that it was built by this repository with \`gh attestation verify <file> --repo superepicfuntime/MoonpoolModManager\`, or compare it with \`SHA256SUMS.txt\`.
`
if (output) writeFileSync(output, text)
else console.log(text)
