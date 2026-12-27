// Runs the browser workflows in the installed Microsoft Edge.
// Usage: npm run test:ui -- [part of a workflow name]
import { readFileSync } from "node:fs"
import { chromium } from "playwright-core"
import { createServer } from "vite"

const read = (name) => readFileSync(new URL(name, import.meta.url), "utf8")
const runWorkflows = new Function(`${read("workflows.js")}\nreturn runWorkflows`)()

const server = await createServer({ logLevel: "warn", server: { port: 1430, hmr: false } })
await server.listen()
const browser = await chromium.launch({ channel: "msedge" })
try {
  const page = await browser.newPage()
  await page.addInitScript({ content: read("mock-backend.js") })
  const base = "http://localhost:1430"
  // The first load can trigger dependency bundling, which reloads the page.
  await page.goto(base, { waitUntil: "networkidle" })
  const results = Object.entries(await runWorkflows(page, process.argv[2], base))
  for (const [name, result] of results) console.log(`${result === "ok" ? "ok  " : "FAIL"} ${name}${result === "ok" ? "" : `\n     ${result}`}`)
  if (!results.length || results.some(([, result]) => result !== "ok")) process.exitCode = 1
} finally {
  await browser.close()
  await server.close()
}
