// Browser workflows for a Playwright page. See DEVELOPMENT.md for how to run them
// through an MCP browser. Each workflow starts from a fresh mock backend.
async function runWorkflows(page, only, base = "http://localhost:1420") {
  const check = (condition, message) => { if (!condition) throw new Error(message) }
  const equal = (actual, expected, message) => check(JSON.stringify(actual) === JSON.stringify(expected), `${message}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(actual)}`)
  const button = (name, scope = page) => scope.getByRole("button", { name, exact: true })
  const row = (name) => page.getByRole("row").filter({ hasText: name })
  const dialog = () => page.getByRole("dialog")
  const calls = (name) => page.evaluate((name) => window.__MOCK__.calls.filter((call) => call.name === name).map((call) => call.args), name)
  const mock = (change) => page.evaluate((change) => { Object.assign(window.__MOCK__, change) }, change)
  const library = async () => { await button("Library").click(); await row("Active Mod").waitFor() }
  const seen = (text, scope = page) => scope.getByText(text).first().waitFor({ timeout: 3000 })

  const workflows = {
    async "dashboard shows catalog totals without errors"() {
      await seen("2 enabled")
      const { version } = await page.evaluate(async () => (await fetch("/package.json")).json())
      await seen(`Moonpool Mod Manager ${version}`)
      equal(await page.getByRole("alert").count(), 0, "alerts")
      check(await button("Launch Game").isEnabled(), "launch should be available")
    },
    async "top-bar search focuses, filters and clears"() {
      await button("Search library").click()
      const search = page.getByRole("textbox", { name: "Search mods" })
      await row("Active Mod").waitFor()
      check(await search.evaluate((element) => element === document.activeElement), "search should have focus")
      await page.keyboard.type("nothing-here")
      await button("Clear Search").click()
      await row("Base Mod").waitFor()
    },
    async "rows offer only the actions valid for their status"() {
      await library()
      await button("Review deployed changes", row("Folder Mod")).waitFor()
      const actions = (name) => row(name).getByRole("button").evaluateAll((items) => items.map((item) => item.getAttribute("aria-label")))
      equal(await actions("Active Mod"), ["Update to v1.1.0", "Edit", "Versions", "Disable", "Remove"], "deployed mod")
      equal(await actions("Base Mod"), ["Deploy", "Edit", "Versions", "Remove"], "staged mod")
      equal(await actions("Off Mod"), ["Edit", "Versions", "Enable", "Remove"], "disabled mod")
      await button("Edit", row("Folder Mod")).hover()
      const tooltip = page.locator("[data-radix-popper-content-wrapper] > div")
      await tooltip.waitFor()
      equal(await tooltip.evaluate((element) => getComputedStyle(element).backgroundColor), "rgb(32, 41, 54)", "tooltip uses the dark theme")
      equal(await actions("Folder Mod"), ["Review source changes", "Review deployed changes", "Edit", "Versions", "Disable", "Remove"], "folder mod")
    },
    async "status badges wrap after two per row"() {
      await library()
      const rows = (name) => row(name).locator('[data-slot="badge"]').evaluateAll((badges) => Object.values(Object.groupBy(badges, (badge) => Math.round(badge.getBoundingClientRect().top))).map((group) => group.length))
      await row("Folder Mod").getByText("Dependency Issue").waitFor()
      equal(await rows("Folder Mod"), [2, 2], "four badges")
      equal(await rows("Active Mod"), [2], "two badges")
      equal(await rows("Off Mod"), [1], "one badge")
      const overlaps = await page.locator('td:has([data-slot="badge"])').evaluateAll((cells) => cells.filter((cell) => {
        const items = [...cell.querySelectorAll('[data-slot="badge"]'), cell.previousElementSibling].map((element) => element.getBoundingClientRect())
        return items.some((a, index) => items.slice(index + 1).some((b) => a.left < b.right - 1 && b.left < a.right - 1 && a.top < b.bottom - 1 && b.top < a.bottom - 1))
      }).map((cell) => cell.textContent))
      equal(overlaps, [], "overlapping badges")
    },
    async "conflicts must be resolved before a deployment applies"() {
      await library()
      await button("Deploy", row("Conflict Mod")).click()
      const apply = button("Apply deployment", dialog())
      check(await apply.isDisabled(), "apply should wait for a resolution")
      await button("Show excluded files (1)", dialog()).click()
      await seen("docs/readme.txt", dialog())
      await dialog().getByLabel("Resolution for plugins/conflict.asi").selectOption("backup_replace")
      await apply.click()
      await seen(/Applied conflict 1\.0\.0/)
      equal((await calls("apply_deployment"))[0].request.resolutions, [{ destination: "plugins/conflict.asi", action: "backup_replace", observedHash: "abc" }], "resolution")
    },
    async "bulk deployment orders dependencies, locks while running and retries only failures"() {
      await library()
      await mock({ delays: { apply_deployment: 250 }, failures: { apply_deployment: { addon: "disk full" } } })
      await button("Deploy All").click()
      await seen("Select all ready mods", dialog())
      check(await dialog().getByLabel("Conflict Mod").isDisabled(), "conflicts cannot be selected")
      await button("Deploy Selected", dialog()).click()
      await page.keyboard.press("Escape")
      check(await dialog().isVisible(), "the dialog should stay open while deploying")
      await seen("disk full", dialog())
      equal((await calls("apply_deployment")).map((call) => call.request.modId), ["base", "addon"], "dependency order")
      await mock({ failures: {} })
      await button("Retry Selected", dialog()).click()
      await seen("Selected mods deployed.")
      equal((await calls("apply_deployment")).map((call) => call.request.modId), ["base", "addon", "addon"], "retry order")
    },
    async "a failed deployment keeps its review open with the error"() {
      await library()
      await mock({ failures: { apply_deployment: "the game file is in use" } })
      await button("Deploy", row("Base Mod")).click()
      await button("Apply deployment", dialog()).click()
      await dialog().getByRole("alert").filter({ hasText: "in use" }).waitFor()
      check(await button("Apply deployment", dialog()).isEnabled(), "apply should be retryable")
      await page.keyboard.press("Escape")
      await dialog().waitFor({ state: "detached" })
    },
    async "disable all reports failures and never carries over the keep-edits choice"() {
      await library()
      await button("Disable All").click()
      await dialog().getByRole("checkbox").check()
      await button("Cancel", dialog()).click()
      await button("Disable", row("Folder Mod")).click()
      await seen(/Disabled Folder Mod/)
      equal((await calls("disable_mod"))[0], { modId: "folder", keepEdits: false }, "single disable")
      await mock({ failures: { disable_mod: { active: "plugins/active.asi was edited" } } })
      await button("Disable All").click()
      await button("Disable 1 Mod(s)", dialog()).click()
      await seen(/Active Mod: plugins\/active\.asi was edited/, dialog())
    },
    async "edit saves identity, dependencies and destinations together"() {
      await library()
      await button("Edit", row("Base Mod")).click()
      await dialog().getByLabel("Deployment destination for base.asi").fill("plugins/renamed.asi")
      await dialog().getByLabel("Mod ID", { exact: true }).fill("renamed-base")
      await dialog().getByLabel("Dependency 1 mod ID").fill("active")
      await dialog().getByLabel("Dependency 1 version range").fill(">=1.0.0")
      await button("Save changes", dialog()).click()
      await seen(/Mod ID changed to renamed-base/, dialog())
      const [{ edit }] = await calls("save_mod_edit")
      equal([edit.modId, edit.id, edit.dependencies, edit.destinations], ["base", "renamed-base", { "1.0.0": [{ id: "active", range: ">=1.0.0" }] }, { "1.0.0": [{ path: "base.asi", destination: "plugins/renamed.asi" }] }], "edit")
      check(!("folderPath" in edit), "an unchanged source folder is not sent")
      await button("Save changes", dialog()).click()
      await page.waitForFunction(() => window.__MOCK__.calls.filter((call) => call.name === "save_mod_edit").length === 2)
      equal((await calls("save_mod_edit"))[1].edit, { ...edit, modId: "renamed-base", dependencies: {}, destinations: {} }, "second save only sends new changes")
    },
    async "file review resets staging without closing"() {
      await library()
      await button("Review deployed changes", row("Folder Mod")).click()
      await seen("folder.asi: staged file changed", dialog())
      await button("Reset staging files", dialog()).click()
      await seen("Staged files match their recorded hashes.", dialog())
      equal(await calls("reset_staging"), [{ modId: "folder", version: "1.0.0", confirm: true }], "reset")
    },
    async "removal needs confirmation"() {
      await library()
      await mock({ confirm: false })
      await button("Remove", row("Off Mod")).click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "plugin:dialog|message"))
      equal(await calls("remove_mod"), [], "cancelled removal")
      await mock({ confirm: true })
      await button("Remove", row("Off Mod")).click()
      await row("Off Mod").waitFor({ state: "detached" })
    },
    async "an update downloads, is reviewed and stages under the same mod"() {
      await library()
      await button("Update to v1.1.0", row("Active Mod")).click()
      await dialog().getByRole("button", { name: /Download/ }).click()
      await seen("Review active-1.1.0.zip")
      equal(await dialog().count(), 0, "open dialogs over the import review")
      equal(await page.getByLabel("Mod ID", { exact: true }).inputValue(), "active", "mod ID")
      await button("Stage mod").click()
      await seen(/Staged Active Mod 2\.0\.0/)
    },
    async "folder import excludes documentation and discards cleanly"() {
      await button("Add Mod", page.getByRole("navigation")).click()
      await mock({ picked: "D:\\mods\\new" })
      await page.getByRole("button", { name: /Local folder/ }).click()
      await button("Choose folder").click()
      await seen("Review new")
      await button("Discard").click()
      await button("Choose folder").click()
      await button("Stage mod").click()
      await seen(/Staged New Mod 2\.0\.0/)
      equal((await calls("discard_import")).length, 1, "discarded reviews")
      equal((await calls("stage_import"))[0].request.destinations.map((item) => item.destination), ["plugins/new.asi", null], "destinations")
    },
    async "settings show save failures and successes"() {
      await button("Settings").click()
      await mock({ failures: { save_settings: "Invalid game folder: the selected path is not a folder" } })
      await button("Save Folders").click()
      await seen(/not a folder/)
      await mock({ failures: {} })
      await button("Save Folders").click()
      await seen("Folders saved.")
      equal(await page.getByRole("alert").count(), 0, "alerts after a successful save")
      await page.getByLabel("Deployment strategy", { exact: true }).selectOption("copy")
      await button("Save Strategy").click()
      await seen("Deployment strategy saved.")
    },
    async "activity filters by mod"() {
      await button("Activity").click()
      const settingsEntry = page.getByRole("main").getByText("Settings saved").filter({ visible: true })
      await settingsEntry.waitFor()
      await page.getByLabel("Filter history by mod").selectOption("active")
      await settingsEntry.waitFor({ state: "hidden" })
    },
    async "rapid focus changes do not stack file scans"() {
      await library()
      await page.waitForTimeout(200)
      await mock({ delays: { verify_deployments: 200, folder_updates: 200 } })
      const count = async () => [(await calls("verify_deployments")).length, (await calls("folder_updates")).length]
      const before = await count()
      await page.evaluate(() => { for (let index = 0; index < 8; index++) window.dispatchEvent(new Event("focus")) })
      await page.waitForTimeout(700)
      equal((await count()).map((value, index) => value - before[index]), [2, 2], "scans")
    },
    async "dialogs trap focus, close with Escape and controls are named"() {
      await library()
      await button("Versions", row("Active Mod")).click()
      await dialog().waitFor()
      for (let index = 0; index < 8; index++) await page.keyboard.press("Tab")
      check(await dialog().evaluate((element) => element.contains(document.activeElement)), "focus should stay in the dialog")
      await page.keyboard.press("Escape")
      await dialog().waitFor({ state: "detached" })
      for (const view of ["Dashboard", "Library", "Activity", "Settings"]) {
        await button(view).click()
        const unnamed = await page.evaluate(() => [...document.querySelectorAll("button, input, select, textarea")].filter((element) => element.offsetParent && !(element.getAttribute("aria-label") || element.textContent.trim() || element.labels?.length)).map((element) => element.outerHTML.slice(0, 120)))
        equal(unnamed, [], `unnamed controls in ${view}`)
      }
    },
    async "the Library hints at hidden columns only when it overflows"() {
      await page.setViewportSize({ width: 1040, height: 800 })
      await page.evaluate(() => { window.__MOCK__.mods.at(-1).name = "A Very Long Descriptive Mod Name That Needs More Room" })
      await library()
      await button("Scroll right").click()
      await page.waitForFunction(() => document.querySelector('[data-scroll-overlay="library-table"]').scrollLeft > 0)
      await page.setViewportSize({ width: 1700, height: 900 })
      await button("Scroll right").waitFor({ state: "detached" })
    },
  }

  const problems = []
  page.on("pageerror", (error) => problems.push(String(error)))
  page.on("console", (message) => { if (message.type() === "error") problems.push(message.text()) })
  const results = {}
  for (const [name, workflow] of Object.entries(workflows)) {
    if (only && !name.includes(only)) continue
    problems.length = 0
    try {
      await page.setViewportSize({ width: 1400, height: 900 })
      await page.goto(base)
      page.setDefaultTimeout(4000)
      await button("Library").waitFor()
      await workflow()
      results[name] = problems.length ? `FAIL console: ${problems.join(" | ")}` : "ok"
    } catch (error) {
      results[name] = `FAIL ${String(error.message ?? error).slice(0, 500)}`
    }
  }
  return results
}
