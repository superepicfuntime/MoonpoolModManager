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
    async "dashboard snapshot shows recent changes and activity names each mod"() {
      await mock({ snapshot: ["off", "folder", "active"], history: [
        { id: 3, modId: "off", modName: "Off Mod", action: "mod_disabled", detail: "Disabled off 1.0.0", createdAt: "2026-01-03T00:00:00Z" },
        { id: 2, modId: "folder", modName: "Folder Mod", action: "mod_staged", detail: "Staged Folder Mod 1.0.0", createdAt: "2026-01-02T00:00:00Z" },
        { id: 1, modId: "active", modName: "Active Mod", action: "mod_enabled", detail: "Enabled active 1.0.0", createdAt: "2026-01-01T00:00:00Z" },
      ] })
      await button("Settings").click()
      await button("Save Folders").click()
      await button("Dashboard").click()
      const snapshot = page.getByText("Library Snapshot", { exact: true }).locator("xpath=ancestor::*[@data-slot='card'][1]")
      await snapshot.getByRole("button", { name: /Off Mod/ }).waitFor()
      equal(await snapshot.locator("button p:first-child").allTextContents(), ["Off Mod", "Folder Mod", "Active Mod"], "snapshot follows recent changes rather than alphabetical library order")
      await seen("Off Mod disabled", page.getByText("Recent Activity", { exact: true }).locator("xpath=ancestor::*[@data-slot='card'][1]"))
      await button("Activity").click()
      await seen("Off Mod disabled", page.getByText("Profile History", { exact: true }).locator("xpath=ancestor::*[@data-slot='card'][1]"))
      await seen("Folder Mod staged", page.getByText("Profile History", { exact: true }).locator("xpath=ancestor::*[@data-slot='card'][1]"))
      await seen("Active Mod deployed", page.getByText("Profile History", { exact: true }).locator("xpath=ancestor::*[@data-slot='card'][1]"))
    },
    async "confirmations use the Moonpool dialog and preserve focus and cancellation"() {
      await mock({ confirm: null })
      await button("Launch Game").click()
      const confirmation = page.locator("[data-confirmation-dialog]")
      await confirmation.waitFor()
      check(await confirmation.getByRole("heading", { name: "Launch with undeployed mods?" }).isVisible(), "themed confirmation has its title")
      check(await confirmation.getByRole("button", { name: "Cancel" }).evaluate((element) => element === document.activeElement), "safe action receives initial focus")
      await page.keyboard.press("Escape")
      await confirmation.waitFor({ state: "hidden" })
      equal(await calls("launch_game"), [], "Escape cancels safely")
      await page.waitForFunction(() => document.activeElement?.textContent === "Launch Game")
      await button("Launch Game").click()
      await confirmation.waitFor()
      await confirmation.getByRole("button", { name: "Launch anyway" }).click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "launch_game") || document.querySelector("[data-confirmation-dialog]"))
      const second = page.locator("[data-confirmation-dialog]")
      if (await second.count()) await second.getByRole("button", { name: "Launch anyway" }).click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "launch_game"))
    },
    async "sidebar changelog opens offline and restores focus after closing"() {
      const trigger = button("Changelog")
      await trigger.focus()
      await page.keyboard.press("Enter")
      const changelog = dialog()
      await changelog.getByRole("heading", { name: "Changelog" }).waitFor()
      const { version } = await page.evaluate(async () => (await fetch("/package.json")).json())
      await changelog.getByRole("heading", { name: version, exact: true }).waitFor()
      await seen("Current version", changelog)
      check(await changelog.getByRole("listitem").count() > 0, "release notes render as a list")
      await changelog.getByRole("heading", { name: "1.0.0", exact: true }).scrollIntoViewIfNeeded()
      check(await changelog.getByRole("heading", { name: "1.0.0", exact: true }).isVisible(), "earlier releases remain available")
      await page.keyboard.press("Escape")
      await changelog.waitFor({ state: "hidden" })
      await page.waitForFunction(() => document.activeElement?.textContent === "Changelog")
      await trigger.click()
      await button("Close", changelog).click()
      await changelog.waitFor({ state: "hidden" })
      await page.waitForFunction(() => document.activeElement?.textContent === "Changelog")
    },
    async "dialog headers stay visible while scrolling at minimum height"() {
      await page.setViewportSize({ width: 1040, height: 680 })
      await button("Changelog").click()
      const modal = dialog()
      await modal.getByRole("heading", { name: "Changelog" }).waitFor()
      await modal.evaluate((element) => { element.scrollTop = element.scrollHeight })
      await page.waitForFunction(() => document.querySelector('[data-scroll-overlay="modal"]').scrollTop > 0)
      const layout = await modal.evaluate((element) => {
        const outer = element.getBoundingClientRect()
        const heading = element.querySelector("h2").getBoundingClientRect()
        const close = element.querySelector('[aria-label="Close"]').getBoundingClientRect()
        return { height: outer.height, top: outer.top, heading: heading.top, close: close.top, closeBottom: close.bottom, viewport: innerHeight }
      })
      check(layout.height >= 600 && layout.height <= layout.viewport - 46, `dialog uses available height with a margin: ${JSON.stringify(layout)}`)
      check(layout.heading >= layout.top && layout.heading < layout.top + 40 && layout.close >= layout.top && layout.closeBottom < layout.top + 65, `header and close stay at the top: ${JSON.stringify(layout)}`)
      await button("Close", modal).click()
      await modal.waitFor({ state: "hidden" })
    },
    async "activity headers align their actions beside descriptions"() {
      await page.setViewportSize({ width: 1040, height: 680 })
      await button("Activity").click()
      await seen("Profile History")
      const layout = await page.getByText("Errors", { exact: true }).evaluate((title) => {
        const header = title.closest('[data-slot="card-header"]')
        const first = header.children[0].getBoundingClientRect()
        const action = header.children[1].getBoundingClientRect()
        return { first: first.top + first.height / 2, action: action.top + action.height / 2, actionLeft: action.left, firstRight: first.right, direction: getComputedStyle(header).flexDirection }
      })
      check(layout.direction === "row" && Math.abs(layout.first - layout.action) < 2 && layout.actionLeft >= layout.firstRight, `activity actions align to the right: ${JSON.stringify(layout)}`)
      const filter = page.getByRole("combobox", { name: "Filter history by mod" })
      check(await filter.isVisible(), "history filter remains available")
    },
    async "library focus checks share in-flight verification without queuing duplicates"() {
      await mock({ delays: { verify_deployments: 650 } })
      await button("Library").click()
      await page.waitForFunction(() => window.__MOCK__.calls.filter((call) => call.name === "verify_deployments").length === 1)
      await page.evaluate(() => { window.dispatchEvent(new Event("focus")); window.dispatchEvent(new Event("focus")) })
      await page.waitForTimeout(100)
      equal((await calls("verify_deployments")).length, 1, "focus calls share the active verification")
      await page.waitForFunction(() => !document.querySelector('[aria-label="Verifying..."]'))
      await page.waitForTimeout(100)
      equal((await calls("verify_deployments")).length, 1, "focus does not queue a redundant verification")
    },
    async "navigation back and forward preserve view history and shortcuts"() {
      check(await button("Go back").isDisabled(), "initial dashboard has no history")
      await button("Library").click()
      await button("Settings").click()
      await button("Go back").click()
      await seen("Mod Library")
      await button("Go forward").click()
      await seen("Folders")
      await page.evaluate(() => window.dispatchEvent(new KeyboardEvent("keydown", { key: "BrowserBack" })))
      await seen("Mod Library")
      await button("Activity").click()
      check(await button("Go forward").isDisabled(), "new navigation clears forward history")
    },
    async "experimental discovery searches sources and sends a result to Add Mod"() {
      const mod = (name) => ({ id: name, name, summary: name, source: "VISE", url: `https://vise.website/mod/${name}`, version: null, category: null })
      await mock({ discoveryResults: {
        "casino:1:": { mods: [mod("diamond-casino")], errors: [], hasMore: true },
        "casino:2:": { mods: [mod("second"), mod("third")], errors: [], hasMore: false },
      } })
      equal(await calls("discover_mods"), [], "startup does not request discovery")
      await button("Discovery").click()
      await seen("Experimental. Results are not vetted or endorsed; verify mods before installing.")
      await seen("No mods found.")
      equal(await calls("discover_mods"), [{ query: "", page: 1, source: "" }], "opening discovery requests defaults once")
      await page.getByRole("textbox", { name: "Search mod websites" }).fill("casino")
      await button("Search").click()
      await seen("diamond-casino")
      await button("Next page").click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "discover_mods" && call.args.page === 2))
      await button("Previous page").click()
      await seen("diamond-casino")
      await page.getByLabel("Filter by source").selectOption("Git repositories")
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "discover_mods" && call.args.source === "Git repositories" && call.args.page === 1))
      await seen("No mods found.")
      check(await button("Next page").count() === 0 || await button("Next page").isDisabled(), "empty source pages cannot advance")
      await page.getByLabel("Filter by source").selectOption("")
      await seen("diamond-casino")
      await page.getByRole("main").getByRole("button", { name: "Add Mod", exact: true }).first().click()
      equal(await page.getByRole("textbox", { name: "Git repository or mod page URL" }).inputValue(), "https://vise.website/mod/diamond-casino", "discovered URL prefilled")
    },
    async "discovery loads once per session and empty search reloads defaults"() {
      await button("Discovery").click()
      await seen("No mods found.")
      equal(await button("Browse mods").count(), 0, "browse button was removed")
      equal(await calls("discover_mods"), [{ query: "", page: 1, source: "" }], "initial request is not duplicated")
      await button("Library").click()
      await button("Discovery").click()
      equal(await calls("discover_mods"), [{ query: "", page: 1, source: "" }], "returning does not repeat the initial request")
      await button("Search").click()
      await page.waitForFunction(() => window.__MOCK__.calls.filter((call) => call.name === "discover_mods").length === 2)
      equal((await calls("discover_mods"))[1], { query: "", page: 1, source: "" }, "explicit empty search reloads defaults")
    },
    async "discovery uses a third column only on wide windows"() {
      await page.setViewportSize({ width: 1600, height: 900 })
      await button("Discovery").click()
      const grid = page.locator("[data-discovery-grid]")
      await grid.waitFor({ state: "attached" })
      const columns = () => grid.evaluate((element) => getComputedStyle(element).gridTemplateColumns.split(" ").length)
      equal(await columns(), 3, "wide discovery uses three columns")
      await page.setViewportSize({ width: 1040, height: 680 })
      equal(await columns(), 2, "minimum-width discovery keeps two columns")
    },
    async "discovery thumbnails use taller previews across layouts"() {
      const mod = (name) => ({ id: name, name, summary: name, source: "VISE", url: `https://vise.website/mod/${name}`, version: null, category: null, thumbnail: "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==" })
      await mock({ discoveryResults: { default: { mods: [mod("First"), mod("Second")], errors: [], hasMore: false } } })
      await button("Discovery").click()
      await seen("First")
      for (const width of [1040, 1440, 1600]) {
        await page.setViewportSize({ width, height: 900 })
        const heights = await page.locator("[data-discovery-thumbnail]").evaluateAll((elements) => elements.map((element) => ({ box: element.getBoundingClientRect().height, image: element.querySelector("img").getBoundingClientRect().height })))
        equal(heights, [{ box: 224, image: 224 }, { box: 224, image: 224 }], `taller thumbnails at ${width}px`)
      }
    },
    async "discovery search can be cleared and resets to default results"() {
      await button("Discovery").click()
      await page.getByRole("textbox", { name: "Search mod websites" }).fill("casino")
      await button("Search").click()
      await seen("Diamond Casino")
      await button("Clear search").click({ position: { x: 10, y: 2 } })
      equal(await page.getByRole("textbox", { name: "Search mod websites" }).inputValue(), "", "search field cleared")
      check(await page.getByRole("textbox", { name: "Search mod websites" }).evaluate((element) => element === document.activeElement), "clearing discovery search returns focus for typing")
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "discover_mods" && call.args.query === ""))
      await seen("No mods found.")
    },
    async "discovery filters can be cleared individually"() {
      await button("Discovery").click()
      await page.getByLabel("Filter by source").selectOption("VISE")
      await button("Clear source filter").click({ position: { x: 8, y: 2 } })
      equal(await page.getByLabel("Filter by source").inputValue(), "", "source reset")
      check(await page.getByLabel("Filter by source").evaluate((element) => element === document.activeElement), "clearing a filter returns focus to the select")
      await page.getByLabel("Filter by category").selectOption("Scripts")
      await button("Clear category filter").focus()
      await page.keyboard.press("Enter")
      equal(await page.getByLabel("Filter by category").inputValue(), "", "category reset")
    },
    async "discovery hide installed filters known mods and keeps pagination available"() {
      const mod = (name, extra = {}) => ({ id: name, name, summary: name, source: "VISE", url: `https://vise.website/mod/${name}`, version: null, category: null, ...extra })
      await mock({ discoveryResults: {
        "installed:1:": { mods: [mod("Staged", { installedId: "staged", installedStatus: "staged" }), mod("Disabled", { installedId: "disabled", installedStatus: "disabled" }), mod("Deployed", { installedId: "active", installedStatus: "enabled" })], errors: [], hasMore: true },
        "installed:2:": { mods: [mod("Available")], errors: [], hasMore: false },
      } })
      await button("Discovery").click()
      await page.getByRole("textbox", { name: "Search mod websites" }).fill("installed")
      await button("Search").click()
      const grid = page.locator("[data-discovery-grid]")
      await seen("Staged", grid)
      const checkbox = page.getByRole("checkbox", { name: "Hide Installed" })
      check(!await checkbox.isChecked(), "installed mods are visible by default")
      const before = (await calls("discover_mods")).filter((call) => call.query === "installed").length
      await checkbox.check()
      await seen("No uninstalled mods found on this page.")
      check(await button("Next page").isEnabled(), "pagination remains available when every result is installed")
      equal((await calls("discover_mods")).filter((call) => call.query === "installed").length, before, "checkbox filters locally without another search")
      await button("Next page").click()
      await seen("Available", grid)
      await button("Previous page").click()
      await seen("No uninstalled mods found on this page.")
      await checkbox.uncheck()
      await seen("Staged", grid)
      await seen("Disabled", grid)
      await seen("Deployed", grid)
    },
    async "discovery clears old results while loading and shows only confirmed runner icons"() {
      const mod = (name,runners,dependencies=[]) => ({id:name,name,summary:name,source:"VISE",url:`https://vise.website/mod/${name}`,version:null,category:null,runners,dependencies})
      await mock({ discoveryResults: { "casino:1:": {mods:[mod("Confirmed",["LARP"],[{id:"vise",range:">=1.2.0"},{id:"vicehook",range:">=1.0.0"},{id:"base",range:">=2.0.0"}]),mod("Unknown",[]),mod("Unconfirmed",["Tequila"]),mod("Another",[])],errors:[],hasMore:true}, "casino:2:": {mods:[mod("Next page mod",[])],errors:[],hasMore:false} } })
      await button("Discovery").click()
      await seen("No mods found.")
      await page.getByRole("textbox",{name:"Search mod websites"}).fill("casino")
      await mock({delays:{discover_mods:650}})
      await button("Search").click()
      await seen("Loading mods...")
      const loading = await page.locator("[data-discovery-loading]").evaluate((element) => {
        const box = element.getBoundingClientRect()
        const icon = element.querySelector("svg").getBoundingClientRect()
        return { icon: icon.left + icon.width / 2, center: box.left + box.width / 2, height: box.height }
      })
      check(Math.abs(loading.icon - loading.center) < 2 && loading.height >= 150, `loading icon is centered in a spacious results area: ${JSON.stringify(loading)}`)
      equal(await page.getByText("No mods found.",{exact:true}).count(),0,"previous empty state clears while loading")
      await seen("Confirmed")
      await seen("Requirements: base >=2.0.0")
      equal(await page.getByText(/^Requirements:.*vise/i).count(),0,"VISE requirements are hidden")
      equal(await page.getByText(/^Requirements:.*vicehook/i).count(),0,"bundled ViceHook requirements are hidden")
      const icon=page.getByRole("img",{name:"Confirmed for LARP"})
      equal(await icon.count(),1,"only matching runner shows an icon")
      await icon.hover()
      await seen("Confirmed for LARP: a source lists this mod as compatible with your configured runner.")
      equal(await page.getByText(/not confirmed|not listed|runners listed/i).count(),0,"unknown and unconfirmed runners are not shown")
      await button("Next page").click()
      await seen("Loading page 2...")
      equal(await page.getByText("Confirmed",{exact:true}).count(),0,"old result clears during pagination")
      await seen("Next page mod")
      await button("Previous page").click()
      await seen("Confirmed")
      equal((await calls("discover_mods")).filter((call)=>call.query==="casino" && call.page===1).length,1,"previous page reuses its result")
    },
    async "discovery pairs odd pages without duplicates and balances the final row"() {
      const mod = (name) => ({ id: name, name, summary: name, source: "VISE", url: `https://vise.website/mod/${name}`, version: null, category: null })
      await mock({ discoveryResults: {
        "pairs:1:": { mods: [mod("One"), mod("Two"), mod("Three")], errors: [], hasMore: true },
        "pairs:2:": { mods: [mod("Four"), mod("Five"), mod("Six")], errors: [], hasMore: true },
        "pairs:3:": { mods: [mod("Seven")], errors: [], hasMore: false },
      } })
      await page.setViewportSize({ width: 1440, height: 900 })
      await button("Discovery").click()
      await page.getByRole("textbox", { name: "Search mod websites" }).fill("pairs")
      await button("Search").click()
      const grid = page.locator("[data-discovery-grid]")
      await seen("Four", grid)
      equal(await grid.locator("[data-slot=card-title]").allTextContents(), ["One", "Two", "Three", "Four"], "odd raw page gets a partner")
      await button("Next page").click()
      await seen("Five", grid)
      equal(await grid.locator("[data-slot=card-title]").allTextContents(), ["Five", "Six"], "following page does not repeat the carried entry")
      await button("Next page").click()
      await seen("Seven", grid)
      equal(await grid.locator("[data-slot=card-title]").allTextContents(), ["Seven"], "final unmatched entry remains visible")
      equal(await grid.locator("[data-discovery-spacer]").count(), 1, "final odd entry has an empty visual slot")
      check(await grid.locator("[data-discovery-spacer]").isVisible(), "the empty slot balances the default two-column layout")
      await button("Previous page").click()
      await seen("Five", grid)
      await button("Previous page").click()
      await seen("Four", grid)
      equal(await grid.locator("[data-slot=card-title]").allTextContents(), ["One", "Two", "Three", "Four"], "previous page remains stable")
    },
    async "discovery searches GTA6-Mods.io and opens its mod page"() {
      await button("Discovery").click()
      await page.getByLabel("Filter by source").selectOption("GTA6-Mods.io")
      await page.getByRole("textbox", { name: "Search mod websites" }).fill("pad")
      await button("Search").click()
      await seen("Pad Remap")
      check((await calls("discover_mods")).some((call) => call.query === "pad" && call.page === 1 && call.source === "GTA6-Mods.io"), "new source is requested separately")
      await page.getByRole("main").getByRole("button", { name: "Add Mod", exact: true }).first().click()
      equal(await page.getByRole("textbox", { name: "Git repository or mod page URL" }).inputValue(), "https://gta6-mods.io/mods/pad-remap", "source page prefilled")
    },
    async "launch warns about staged mods and respects cancellation"() {
      await mock({ confirm: false })
      await button("Launch Game").click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "plugin:dialog|message"))
      const confirmation = (await calls("plugin:dialog|message"))[0]
      check(confirmation.message.includes("Addon Mod") && confirmation.message.includes("Base Mod"), "warning lists staged mods")
      equal(await calls("launch_game"), [], "cancel does not launch")
      await mock({ confirm: true })
      await button("Launch Game").click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "launch_game"))
    },
    async "launch locks immediately and waits ten seconds before switching to detection"() {
      await mock({ confirm: true, delays: { launch_game: 100 } })
      await button("Launch Game").click()
      await seen("Launching...")
      check(await button("Launch Game").isDisabled(), "button locks during preflight and launch")
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "launch_game"))
      await mock({ launchRunning: true })
      await page.evaluate(() => window.dispatchEvent(new Event("focus")))
      await page.waitForTimeout(9000)
      check(await button("Launch Game").isDisabled(), "button stays locked during the grace period")
      equal(await page.getByText("Game Running", { exact: true }).count(), 0, "detection is not shown before the grace expires")
      await page.waitForFunction(() => document.querySelector('[title="The game is already running"]'))
      check(await button("Game Running").isDisabled(), "detected process keeps the button locked afterward")
      equal((await calls("launch_game")).length, 1, "a duplicate click cannot relaunch")
    },
    async "launch failures unlock immediately and backend launch state is reflected"() {
      await mock({ confirm: true, failures: { launch_game: "could not open executable" } })
      await button("Launch Game").click()
      await seen("could not open executable")
      check(await button("Launch Game").isEnabled(), "failed spawn does not keep the grace lock")
      await mock({ failures: {}, launchStarting: true })
      await page.evaluate(() => window.dispatchEvent(new Event("focus")))
      await seen("Launching...")
      check(await button("Launch Game").isDisabled(), "backend launch state locks the button")
      await mock({ launchStarting: false })
      await page.evaluate(() => window.dispatchEvent(new Event("focus")))
      await page.waitForFunction(() => !document.querySelector('[title="Waiting for the game to open"]'))
      check(await button("Launch Game").isEnabled(), "expired backend state unlocks the button")
    },
    async "launch warns about deployed dependency issues"() {
      await mock({ confirm: true })
      await page.evaluate(() => { window.__MOCK__.mods = window.__MOCK__.mods.filter((mod) => mod.status !== "staged") })
      await button("Launch Game").click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "plugin:dialog|message" && call.args.message.toLowerCase().includes("deployed mods have issues")))
      check((await calls("plugin:dialog|message"))[0].message.includes("Folder Mod"), "deployed dependency warning names the mod")
    },
    async "launch is blocked while deployments are active and restored afterward"() {
      await library()
      await mock({ delays: { apply_deployment: 900 } })
      await button("Deploy", row("Base Mod")).click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "apply_deployment"))
      await seen("Deploying mods...")
      check(await button("Launch Game").isDisabled(), "game launch is disabled while applying files")
      equal(await calls("launch_game"), [], "deployment does not launch the game")
      await seen("Applied Base Mod 1.0.0.")
      check(await button("Launch Game").isEnabled(), "game launch is restored after deployment")
    },
    async "launch is blocked during rollback and restored after completion"() {
      await library()
      await mock({ delays: { rollback_mods: 900 }, rollbackCandidates: [{ modId: "active", name: "Active Mod", current: "1.0.0", previous: "0.9.0" }] })
      await button("Versions", row("Active Mod")).click()
      await button("Roll back to previous", dialog()).click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "rollback_mods"))
      await seen("Mod operations...")
      check(await page.locator('button[title="Wait for mod operations to finish before launching"]').isDisabled(), "rollback blocks launch")
      equal(await calls("launch_game"), [], "rollback does not launch")
      await seen("Rolled back Active Mod to 0.9.0.")
      check(await button("Launch Game").isEnabled(), "launch is restored after rollback")
    },
    async "failed critical operations restore launch and preserve the error"() {
      await library()
      await mock({ delays: { rollback_mods: 400 }, failures: { rollback_mods: "rollback failed" }, rollbackCandidates: [{ modId: "active", name: "Active Mod", current: "1.0.0", previous: "0.9.0" }] })
      await button("Versions", row("Active Mod")).click()
      await button("Roll back to previous", dialog()).click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "rollback_mods"))
      await seen("Mod operations...")
      await seen("rollback failed", dialog())
      await page.waitForFunction(() => !document.querySelector('[title="Wait for mod operations to finish before launching"]'))
      check(await dialog().isVisible(), "failure remains available in the versions dialog")
    },
    async "launch is blocked during staging and by another window's critical operation"() {
      await mock({ delays: { stage_import: 900 }, repositoryRelease: { tag: "v1.0.0", name: "Release", url: "https://github.com/owner/new/releases/v1.0.0", prerelease: false, assets: [{ id: 1, name: "mod.zip", url: "https://github.com/owner/new/mod.zip", size: 10, supported: true, reason: null }] } })
      await button("Add Mod", page.getByRole("navigation")).click()
      await page.getByRole("textbox", { name: "Git repository or mod page URL" }).fill("https://github.com/owner/new")
      await button("Check stable release").click()
      await button("Download & Review").click()
      await button("Stage mod").click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "stage_import"))
      await seen("Mod operations...")
      check(await button("Launch Game").isDisabled(), "staging blocks launch")
      await page.waitForFunction(() => !document.querySelector('[title="Wait for mod operations to finish before launching"]'))
      check(await button("Launch Game").isEnabled(), "launch is restored after staging")
      await mock({ launchCritical: true })
      await page.evaluate(() => window.dispatchEvent(new Event("focus")))
      await page.waitForFunction(() => document.querySelector('[title="Wait for mod operations to finish before launching"]'))
      check(await button("Launch Game").isDisabled(), "another window's operation blocks launch")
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
    async "library search and filters have clear controls"() {
      await library()
      await page.getByRole("textbox", { name: "Search mods" }).fill("Base")
      await button("Clear library search").click({ position: { x: 8, y: 2 } })
      equal(await page.getByRole("textbox", { name: "Search mods" }).inputValue(), "", "library search reset")
      check(await page.getByRole("textbox", { name: "Search mods" }).evaluate((element) => element === document.activeElement), "clearing library search returns focus for typing")
      await page.getByLabel("Filter mods").selectOption("staged")
      await button("Clear mod filter").click({ position: { x: 8, y: 2 } })
      equal(await page.getByLabel("Filter mods").inputValue(), "all", "library filter reset")
      check(await page.getByLabel("Filter mods").evaluate((element) => element === document.activeElement), "clearing a library filter returns focus to the select")
    },
    async "disabled mods are checked and show available updates without enabling them"() {
      await page.evaluate(() => { const state=window.__MOCK__; const mod=state.mods.find((item)=>item.id==="off"); mod.repository="owner/off"; state.inspectionIdentity={id:"off",name:"Off Mod"}; state.inspectionVersion="1.1.0"; state.editDestinations.off={"1.0.0":[{path:"plugins/new.asi",destination:"plugins/new.asi"}]}; state.updates.off={repository:"owner/off",release:{...state.updates.active.release,tag:"v1.1.0"},comparison:"newer"} })
      await library()
      await button("Check All Updates").click()
      try { await page.waitForFunction(() => window.__MOCK__.calls.some((call)=>call.name==="check_mod_updates" && call.args.modId==="off")) } catch { throw new Error(`disabled check missing: ${JSON.stringify(await calls("check_mod_updates"))}`) }
      await row("Off Mod").getByRole("img",{name:"Update Available"}).waitFor()
      await page.getByLabel("Filter mods").selectOption("updates")
      await row("Off Mod").waitFor()
      await button("Update to v1.1.0",row("Off Mod")).click()
      try { await page.waitForFunction(() => window.__MOCK__.calls.some((call)=>call.name==="stage_import")) } catch { throw new Error(`disabled update did not stage: ${JSON.stringify(await calls("download_git"))}; ${JSON.stringify(await calls("inspect_import"))}; ${await page.getByRole("main").innerText()}`) }
      equal(await calls("apply_deployment"),[],"a disabled mod update is staged without enabling it")
      await seen("Updated Off Mod 1.1.0. It remains disabled.")
      await page.getByLabel("Filter mods").selectOption("all")
      await row("Off Mod").getByText("Disabled",{exact:true}).waitFor()
      check(await button("Enable", row("Off Mod")).isVisible(), "disabled mod remains disabled and offers Enable")
    },
    async "clear controls stay clickable at the minimum window width"() {
      await page.setViewportSize({ width: 1040, height: 800 })
      await library()
      const search = page.getByRole("textbox", { name: "Search mods" })
      await search.fill("missing")
      const clear = button("Clear library search")
      const before = await clear.boundingBox()
      await clear.hover({ position: { x: 8, y: 1 } })
      await page.mouse.down()
      const during = await clear.boundingBox()
      equal(during.y, before.y, "clear button stays in place while pressed")
      await page.mouse.up()
      equal(await search.inputValue(), "", "edge click clears the narrow search field")
      check(await search.evaluate((element) => element === document.activeElement), "focus returns to the narrow search field")
      await page.getByLabel("Filter mods").selectOption("staged")
      await button("Clear mod filter").click({ position: { x: 8, y: 1 } })
      equal(await page.getByLabel("Filter mods").inputValue(), "all", "edge click clears a narrow filter")
    },
    async "mod settings edit and restore a detected file with confirmation"() {
      await library()
      await mock({ modSettings: { active: [{ path: "plugins/active.ini", destination: "plugins/active.ini", exists: true, editable: true, defaultAvailable: true, content: "enabled=true", defaultContent: "enabled=true", hash: "original", issue: null }] } })
      await button("Mod settings", row("Active Mod")).click()
      const editor = dialog().getByRole("textbox", { name: "Configuration text" })
      await editor.waitFor()
      equal(await editor.inputValue(), "enabled=true", "loads existing config")
      equal(await dialog().locator("pre").getByText("enabled", { exact: true }).getAttribute("class"), "text-sky-300", "native editor has a syntax-highlighted key")
      await editor.fill("enabled=false")
      await button("Save configuration", dialog()).click()
      await seen("Configuration saved.", dialog())
      equal((await calls("save_mod_setting"))[0].save.content, "enabled=false", "sends edited text")
      await button("Restore defaults", dialog()).click()
      check((await calls("reset_mod_setting")).length === 0, "reset requires confirmation")
      await button("Confirm restore", dialog()).click()
      await seen("Default configuration restored.", dialog())
      equal(await editor.inputValue(), "enabled=true", "restores verified default")
    },
    async "mod settings are text only and preserve comments and formatting"() {
      await library()
      await mock({ modSettings: { active: [{ path: "plugins/active.ini", destination: "plugins/active.ini", exists: true, editable: true, defaultAvailable: true, content: "[General]\n; Feature switch\nEnabled=true\nCount=2", defaultContent: "[General]\n; Feature switch\nEnabled=true\nCount=2", hash: "original", issue: null }] } })
      await button("Mod settings", row("Active Mod")).click()
      const editor = dialog().getByRole("textbox", { name: "Configuration text" })
      equal(await editor.inputValue(), "[General]\n; Feature switch\nEnabled=true\nCount=2", "comments and text are retained")
      equal(await button("Options", dialog()).count(), 0, "structured controls are not shown")
      await editor.fill("[General]\n; Feature switch\nEnabled=false\nCount=3")
      await button("Save configuration", dialog()).click()
      await seen("Configuration saved.", dialog())
      equal((await calls("save_mod_setting"))[0].save.content, "[General]\n; Feature switch\nEnabled=false\nCount=3", "manual edits preserve original formatting")
    },
    async "mod settings merge missing defaults only after confirmation"() {
      await library()
      await mock({ modSettings: { active: [{ path: "plugins/active.ini", destination: "plugins/active.ini", exists: true, editable: true, defaultAvailable: true, mergeSupported: true, mergeAvailable: true, newSettingsAvailable: true, content: "enabled=false", defaultContent: "enabled=true\n; new option\ncount=2", hash: "original", issue: null }] } })
      await button("Mod settings", row("Active Mod")).click()
      await button("Merge new defaults", dialog()).click()
      await seen("count", dialog())
      await seen("2", dialog())
      equal(await dialog().getByRole("table").getByText("enabled").count(), 0, "copied values are not shown as changes")
      equal(await calls("merge_mod_setting"), [], "merge requires confirmation")
      await button("Confirm merge", dialog()).click()
      await seen("Existing values were carried into the new configuration template.", dialog())
      equal(await dialog().getByRole("textbox", { name: "Configuration text" }).inputValue(), "enabled=false\n; new option\ncount=2", "user value is preserved")
    },
    async "mod settings can replace current values with the new defaults explicitly"() {
      await library()
      await mock({ modSettings: { active: [{ path: "plugins/active.ini", destination: "plugins/active.ini", exists: true, editable: true, defaultAvailable: true, mergeSupported: true, mergeAvailable: true, newSettingsAvailable: true, content: "enabled=false", defaultContent: "enabled=true\ncount=2", hash: "original", issue: null }] } })
      await button("Mod settings", row("Active Mod")).click()
      await button("Merge new defaults", dialog()).click()
      await button("Use new defaults instead", dialog()).click()
      await seen("This replaces your current values with the new defaults. You can restore them from Previous backups.", dialog())
      equal(await calls("reset_mod_setting"), [], "replacement requires confirmation")
      await button("Confirm replace", dialog()).click()
      await seen("New default configuration applied; previous values are available in backups.", dialog())
      equal(await dialog().getByRole("textbox", { name: "Configuration text" }).inputValue(), "enabled=true\ncount=2", "new defaults replace user values explicitly")
      equal(await calls("merge_mod_setting"), [], "replacement does not call merge")
    },
    async "mod settings offer replacement when an unsafe configuration cannot be merged"() {
      await library()
      await mock({ modSettings: { active: [{ path: "plugins/active.ini", destination: "plugins/active.ini", exists: true, editable: true, defaultAvailable: true, mergeSupported: true, mergeAvailable: false, mergeIssue: "This configuration could not be merged safely.", content: "enabled=false", defaultContent: "enabled=true", hash: "original", issue: null }] } })
      await button("Mod settings", row("Active Mod")).click()
      await button("Merge new defaults", dialog()).click()
      check(await button("Keep my values", dialog()).isDisabled(), "unsafe transfer is not offered")
      await button("Confirm replace", dialog()).click()
      equal((await calls("reset_mod_setting"))[0].reset.confirm, true, "unsafe config can still be explicitly replaced")
    },
    async "mod settings select a primary file and opt into automatic defaults"() {
      const file = (path) => ({ path, destination: path, exists: true, editable: true, defaultAvailable: true, mergeSupported: true, mergeAvailable: true, newSettingsAvailable: true, content: path, defaultContent: path, hash: "original", issue: null })
      await mock({ modSettings: { active: [file("plugins/active.ini"), file("plugins/other.ini")] }, preferredSettings: { active: "plugins/other.ini" }, configBadges: { active: true } })
      await library()
      await page.getByRole("img", { name: "New configuration defaults" }).waitFor()
      await button("Mod settings", row("Active Mod")).click()
      equal(await dialog().getByLabel("Configuration file").inputValue(), "plugins/other.ini", "preferred file opens initially")
      await button("Clear primary configuration", dialog()).click()
      equal((await calls("set_preferred_mod_setting"))[0], { modId: "active", path: null }, "primary can be cleared")
      await dialog().getByLabel("Configuration file").selectOption("plugins/active.ini")
      await button("Set as primary configuration", dialog()).click()
      equal((await calls("set_preferred_mod_setting"))[1], { modId: "active", path: "plugins/active.ini" }, "primary can be changed")
      await dialog().getByRole("checkbox", { name: "Automatically merge new defaults on deployment" }).check()
      equal((await calls("set_auto_merge_mod_settings"))[0], { modId: "active", enabled: true }, "automatic merge is opt-in")
      await seen("New configuration settings are available for this file.", dialog())
    },
    async "mod settings preview and restore earlier backups"() {
      await library()
      await mock({ modSettings: { active: [{ path: "plugins/active.ini", destination: "plugins/active.ini", exists: true, editable: true, defaultAvailable: true, content: "enabled=false", defaultContent: "enabled=true", hash: "original", issue: null }] }, configBackups: { active: [{ id: "1/plugins/active.ini/backup", version: "1.0.0", createdAt: 1700000000, size: 12, hash: "backup" }] } })
      await button("Mod settings", row("Active Mod")).click()
      await button("Previous backups", dialog()).click()
      await dialog().getByRole("button", { name: /1\.0\.0/ }).click()
      await seen("enabled=true", dialog())
      equal(await calls("restore_mod_setting_backup"), [], "preview does not restore")
      await button("Restore this backup", dialog()).click()
      await button("Confirm restore", dialog()).click()
      await seen("Configuration backup restored.", dialog())
      equal(await dialog().getByRole("textbox", { name: "Configuration text" }).inputValue(), "enabled=true", "backup restored")
    },
    async "mod versions offer rollback to the previous successful version"() {
      await library()
      await mock({ rollbackCandidates: [{ modId: "active", name: "Active Mod", current: "1.0.0", previous: "0.9.0" }] })
      await button("Versions", row("Active Mod")).click()
      await button("Roll back to previous", dialog()).click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "rollback_mods"))
      equal((await calls("rollback_mods"))[0], { modId: "active", confirm: true }, "mod rollback confirmed")
    },
    async "profile rollback from Settings returns to Library with feedback"() {
      await button("Settings").click()
      await mock({ rollbackCandidates: [{ modId: "active", name: "Active Mod", current: "1.0.0", previous: "0.9.0" }] })
      await button("Roll back profile").click()
      await seen("Mod Library")
      await seen("Rolled back 1 mod(s).")
      equal((await calls("rollback_mods"))[0], { modId: null, confirm: true }, "profile rollback confirmed")
    },
    async "mod settings keep disabled controls visible when there is no configuration"() {
      await library()
      check(await button("Mod settings", row("Base Mod")).isVisible(), "unavailable mod settings remain visible")
      check(await button("Mod settings", row("Base Mod")).isDisabled(), "unavailable mod settings are disabled in Library")
      await mock({ modSettings: { active: [] } })
      await button("Mod settings", row("Active Mod")).click()
      await seen(/No configuration files were detected/)
      await seen(/Moonpool checks mod-specific folders and names matching deployed files/)
      check(await dialog().getByRole("textbox", { name: "Configuration text" }).isDisabled(), "empty editor remains visible and disabled")
      check(await button("Save configuration", dialog()).isDisabled(), "save remains visible and disabled")
      check(await button("Restore defaults", dialog()).isDisabled(), "restore remains visible and disabled")
    },
    async "library selection supports filtered select all and scoped bulk actions"() {
      await library()
      await row("Active Mod").getByRole("checkbox").check()
      await seen("1 mod(s) selected")
      check(await button("Remove Selected (1)").isEnabled(), "selected removal")
      await button("Disable Selected (1)").click()
      await button("Disable 1 Mod(s)", dialog()).click()
      await seen("Disabled 1 mod(s). Staged versions were retained.")
      equal((await calls("disable_mod")).map((call) => call.modId), ["active"], "only selected mod disabled")
      await button("Clear selection").click()
      await page.getByLabel("Search mods").fill("Base")
      await page.getByRole("checkbox", { name: "Select all visible mods" }).check()
      await seen("1 mod(s) selected")
      await page.getByLabel("Search mods").fill("")
      await row("Addon Mod").getByRole("checkbox").check()
      check(await page.getByRole("checkbox", { name: "Select all visible mods" }).evaluate((input) => input.indeterminate), "partial selection")
      await button("Deploy Selected (2)").click()
      equal(await dialog().getByRole("checkbox").count(), 3, "selection limits the deployment plans")
      await button("Deploy Selected", dialog()).click()
      await seen("Selected mods deployed.")
      equal((await calls("apply_deployment")).map((call) => call.request.modId), ["base", "addon"], "selected dependency order")
    },
    async "library action buttons fit one row at the minimum window width"() {
      await page.setViewportSize({ width: 1040, height: 800 })
      await library()
      equal(await button("Update All (2)").innerText(), "Update All (2)", "global update label includes folder changes")
      equal(await button("Deploy All").innerText(), "Deploy All", "global deploy label")
      equal(await button("Disable All").innerText(), "Disable All", "global disable label")
      await page.getByRole("checkbox", { name: "Select all visible mods" }).check()
      const toolbar = page.locator("[data-library-toolbar]")
      await toolbar.waitFor()
      const geometry = await toolbar.evaluate((element) => {
        const rect = (item) => { const { left, right, top, bottom } = item.getBoundingClientRect(); return { left, right, top, bottom } }
        return { toolbar: rect(element), items: [...element.children].map(rect), scroll: element.scrollWidth, width: element.clientWidth }
      })
      equal(geometry.items.length, 10, "search, sort, filter and all seven actions")
      check(geometry.items.every((item) => Math.abs(item.top - geometry.items[0].top) <= 3), "controls stay in a single row")
      check(geometry.items.every((item) => item.left >= geometry.toolbar.left && item.right <= geometry.toolbar.right + 1), `controls fit without clipping: ${JSON.stringify({ width: geometry.toolbar.right - geometry.toolbar.left, overflow: geometry.scroll - geometry.width, last: geometry.items.at(-1).right - geometry.toolbar.right })}`)
      check(geometry.scroll <= geometry.width + 1, "toolbar has no horizontal overflow")
      check(await button("Remove Selected (6)").isEnabled(), "compact labels remain accessible")
    },
    async "library actions align right after sorting with space on wide windows"() {
      await page.setViewportSize({ width: 1440, height: 800 })
      await library()
      const toolbar = page.locator("[data-library-toolbar]")
      const geometry = await toolbar.evaluate((element) => {
        const rect = (item) => { const { left, right } = item.getBoundingClientRect(); return { left, right } }
        const [search, sort, filter, check, ...actions] = [...element.children]
        return { toolbar: rect(element), search: rect(search), sort: rect(sort), filter: rect(filter), check: rect(check), last: rect(actions.at(-1)) }
      })
      check(geometry.search.left - geometry.toolbar.left < 2, "search starts at the left of the toolbar")
      check(geometry.check.left - geometry.filter.right > 50, "free space separates sorting and actions")
      check(geometry.toolbar.right - geometry.last.right < 2, "actions align to the right edge")
    },
    async "library selected actions fit at the default and previous window widths"() {
      const {app}=await page.evaluate(async()=> (await fetch("/src-tauri/tauri.conf.json")).json())
      for(const width of [app.windows[0].width,1280]) {
        await page.setViewportSize({width,height:app.windows[0].height})
        await library()
        await page.getByRole("checkbox",{name:"Select all visible mods"}).check()
        const toolbar=page.locator("[data-library-toolbar]")
        const geometry=await toolbar.evaluate((element)=>({width:element.clientWidth,scroll:element.scrollWidth,items:[...element.children].map((item)=>({left:item.getBoundingClientRect().left,right:item.getBoundingClientRect().right}))}))
        check(geometry.scroll<=geometry.width+1,`selection does not scroll at ${width}: ${JSON.stringify(geometry)}`)
        check(geometry.items.every((item)=>item.right<=geometry.items[0].left+geometry.width+1),`selected actions fit at ${width}`)
        await button("Clear selection").click()
      }
    },
    async "sort labels expand instead of clipping when space is available"() {
      await page.setViewportSize({ width: 1150, height: 800 })
      await library()
      const sort = page.getByRole("combobox", { name: "Sort mods" })
      for (const value of ["default", "date-newest", "date-oldest", "updates"]) {
        await sort.selectOption(value)
        const width = await sort.evaluate((element) => {
          const style = getComputedStyle(element)
          const canvas = document.createElement("canvas")
          const context = canvas.getContext("2d")
          context.font = `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`
          return { width: element.clientWidth, text: context.measureText(element.selectedOptions[0].text).width }
        })
        check(width.width - width.text > 24, `sort label fits with room for the arrow: ${JSON.stringify(width)}`)
      }
    },
    async "staged mods can be disabled without deploying them"() {
      await library()
      await button("Disable", row("Base Mod")).click()
      await seen("Disabled Base Mod. Staged versions were retained.")
      equal((await calls("disable_mod"))[0], { modId: "base", keepEdits: false }, "staged mod disabled directly")
      equal(await calls("apply_deployment"), [], "no deployment was needed")
      check(await button("Enable", row("Base Mod")).isEnabled(), "disabled mod can be enabled")
    },
    async "library filters combine with search and preserve selections"() {
      await library()
      const filters = page.getByRole("combobox", { name: "Filter mods" })
      const choose = (name) => filters.selectOption({ label: name })
      const visible = () => page.locator("tbody tr").evaluateAll((rows) => rows.map((row) => row.querySelector("td:nth-child(2)").textContent))
      await choose("Updates")
      equal(await visible(), ["Active Mod", "Folder Mod"], "repository and folder changes")
      await choose("Staged")
      equal(await visible(), ["Addon Mod", "Base Mod", "Conflict Mod"], "staged mods")
      await row("Base Mod").getByRole("checkbox").check()
      await choose("Enabled")
      equal(await visible(), ["Active Mod", "Folder Mod"], "enabled mods")
      await choose("Disabled")
      equal(await visible(), ["Off Mod"], "disabled mods")
      await choose("Issues")
      equal(await visible(), ["Addon Mod", "Folder Mod"], "dependency and deployed issues")
      await page.getByLabel("Search mods").fill("missing")
      await seen("No matching mods")
      await button("Clear Search and Filters").click()
      check(await row("Base Mod").getByRole("checkbox").isChecked(), "filters preserve existing selection")
      equal(await visible(), ["Active Mod", "Addon Mod", "Folder Mod", "Base Mod", "Conflict Mod", "Off Mod"], "clear restores all mods")
    },
    async "library diagnostics surfaces overlapping ownership and opens explicit resolution actions"() {
      await mock({ ownership: [
        { destination: "plugins/shared.asi", owner: { modId: "active", name: "Active Mod", version: "1.0.0", status: "enabled" }, claimants: [{ modId: "active", name: "Active Mod", version: "1.0.0", status: "enabled" }, { modId: "base", name: "Base Mod", version: "1.0.0", status: "staged" }] },
        { destination: "scripts/shared.luau", owner: null, claimants: [{ modId: "addon", name: "Addon Mod", version: "1.0.0", status: "staged" }, { modId: "conflict", name: "Conflict Mod", version: "1.0.0", status: "staged" }] },
      ] })
      await library()
      await row("Base Mod").getByRole("img", { name: "Overlapping file ownership" }).waitFor()
      await button("Review conflicts and dependencies").click()
      await seen("plugins/shared.asi", dialog())
      await seen("Current owner: Active Mod 1.0.0.", dialog())
      await seen("scripts/shared.luau", dialog())
      equal(await calls("apply_deployment"), [], "opening diagnostics does not deploy")
      await button("Edit Conflict Mod", dialog()).click()
      await dialog().getByRole("heading", { name: "Edit: Conflict Mod" }).waitFor()
    },
    async "resolved conflicts stay out of warnings and can be changed from condensed diagnostics"() {
      await mock({ ownership: [{ destination: "plugins/shared.asi", owner: { modId: "active", name: "Active Mod", version: "1.0.0", status: "enabled" }, claimants: [{ modId: "active", name: "Active Mod", version: "1.0.0", status: "enabled" }, { modId: "base", name: "Base Mod", version: "1.0.0", status: "staged" }], resolved: true, resolvedClaimants: ["base"] }] })
      await library()
      equal(await row("Base Mod").getByRole("img", { name: "Overlapping file ownership" }).count(), 0, "resolved ownership is not a warning")
      await button("Review conflicts and dependencies").click()
      await seen("No unresolved overlapping destinations were found.", dialog())
      const summary = dialog().locator("summary").filter({ hasText: "Resolved conflicts (1)" })
      equal(await summary.evaluate((element) => element.parentElement.open), false, "resolved conflicts start collapsed")
      await summary.click()
      await seen("plugins/shared.asi", dialog())
      await button("Change resolution for Base Mod", dialog()).click()
      await dialog().getByRole("heading", { name: "Deployment review: Base Mod 1.0.0" }).waitFor()
    },
    async "library diagnostics suggests compatible versions and explicitly replaces dependency IDs"() {
      await mock({ issues: {
        addon: [{ id: "base", range: ">=2.0.0", status: "incompatible", detail: "Enabled version 1.0.0 does not satisfy >=2.0.0.", suggestions: [{ modId: "base", name: "Base Mod", version: "2.0.0", status: "staged" }] }],
        folder: [{ id: "sharedcore", range: ">=1.0.0", status: "missing", detail: "The dependency is not installed.", suggestions: [{ modId: "active", name: "Active Mod", version: "1.0.0", status: "enabled" }] }],
      }, dependencies: { addon: [{ id: "base", range: ">=2.0.0" }], folder: [{ id: "sharedcore", range: ">=1.0.0" }] } })
      await library()
      await button("Review conflicts and dependencies").click()
      await seen("Base Mod 2.0.0 · staged", dialog())
      await button("Use active", dialog()).click()
      await seen("Updated Folder Mod to use dependency active.", dialog())
      equal((await calls("set_dependencies"))[0], { modId: "folder", version: "1.0.0", dependencies: [{ id: "active", range: ">=1.0.0" }] }, "dependency replacement preserves range")
      await button("Deploy Base Mod 2.0.0", dialog()).click()
      await seen("Applied Base Mod 2.0.0.")
      equal((await calls("apply_deployment"))[0].request, { modId: "base", version: "2.0.0", resolutions: [] }, "suggested version deployed directly")
    },
    async "folder actions open the version and source without selecting a row"() {
      await library()
      await button("Open staged folder", row("Active Mod")).click()
      equal((await calls("open_mod_folder"))[0], { modId: "active", version: "1.0.0", source: false }, "staged folder")
      await button("Open source folder", row("Folder Mod")).click()
      equal((await calls("open_mod_folder"))[1], { modId: "folder", version: "1.0.0", source: true }, "source folder")
      check(!await row("Active Mod").getByRole("checkbox").isChecked() && !await row("Folder Mod").getByRole("checkbox").isChecked(), "opening does not select")
      await mock({ failures: { open_mod_folder: "folder is unavailable" } })
      await button("Open staged folder", row("Base Mod")).click()
      await seen("folder is unavailable")
    },
    async "GitHub links clean releases and tracking parameters before checking or saving"() {
      await button("Add Mod", page.getByRole("navigation")).click()
      const repository = page.getByRole("textbox", { name: "Git repository" })
      await repository.fill("https://github.com/ILemonsU/AirPods-Max-VI/releases")
      await button("Check stable release").click()
      equal((await calls("check_repository"))[0], { repository: "ILemonsU/AirPods-Max-VI" }, "repository from releases page")
      equal(await repository.inputValue(), "ILemonsU/AirPods-Max-VI", "cleaned field")
      await library()
      await button("Edit", row("Base Mod")).click()
      await dialog().getByRole("textbox", { name: "Git repository" }).fill("https://github.com/ILemonsU/AirPods-Max-VI?ref=gtamods")
      await button("Save changes", dialog()).click()
      equal((await calls("save_mod_edit"))[0].edit.repository, "ILemonsU/AirPods-Max-VI", "cleaned saved repository")
      equal(await dialog().getByRole("textbox", { name: "Git repository" }).inputValue(), "ILemonsU/AirPods-Max-VI", "cleaned edit field")
    },
    async "add and edit warn immediately when a mod ID exists"() {
      await library()
      await button("Edit", row("Base Mod")).click()
      const editId = dialog().getByRole("textbox", { name: "Mod ID", exact: true })
      await editId.fill("ACTIVE")
      await seen("A mod with this ID already exists: Active Mod.", dialog())
      await editId.fill("BASE")
      equal(await dialog().getByText(/A mod with this ID already exists/).count(), 0, "case-only own ID is allowed")
      await button("Close", dialog()).click()
      await button("Add Mod", page.getByRole("navigation")).click()
      await button("Archive Import a .zip, .vmod, .7z, or .rar archive.").click()
      await mock({ picked: "D:\\mods\\new.zip" })
      await button("Choose archive").click()
      const addId = page.getByRole("textbox", { name: "Mod ID", exact: true })
      await addId.fill("active")
      await seen("A mod with this ID already exists: Active Mod.")
    },
    async "selected removal confirms once and continues after a failure"() {
      await library()
      await row("Off Mod").getByRole("checkbox").check()
      await row("Base Mod").getByRole("checkbox").check()
      await mock({ failures: { remove_mod: { off: "file in use" } } })
      await button("Remove Selected (2)").click()
      await seen("Off Mod: file in use")
      equal((await calls("remove_mod")).map((call) => call.modId), ["base", "off"], "all selected mods attempted")
      equal((await calls("plugin:dialog|message")).length, 1, "one confirmation")
      await row("Base Mod").waitFor({ state: "detached" })
    },
    async "clicking a Library row toggles selection without intercepting buttons or links"() {
      await library()
      const active = row("Active Mod")
      const selection = active.getByRole("checkbox")
      await active.getByText("Active Mod", { exact: true }).click()
      check(await selection.isChecked(), "the name selects the row")
      await active.getByText("1.0.0", { exact: true }).click()
      check(!await selection.isChecked(), "the version toggles the row off")
      await active.getByText("Deployed", { exact: true }).click()
      check(await selection.isChecked(), "the status selects the row")
      await active.getByRole("link", { name: "GitHub" }).click()
      check(await selection.isChecked(), "the source link does not toggle selection")
      equal((await calls("plugin:opener|open_url")).length, 1, "source link still opens")
      await button("Edit", active).click()
      await dialog().waitFor()
      await page.keyboard.press("Escape")
      check(await selection.isChecked(), "row buttons do not toggle selection")
      await selection.click()
      check(!await selection.isChecked(), "the checkbox itself toggles just once")
      await selection.focus()
      await page.keyboard.press("Space")
      check(await selection.isChecked(), "keyboard selection still works")
      await active.getByText("Active Mod", { exact: true }).click()
      check(!await selection.isChecked(), "the row toggles off again")
    },
    async "shift clicking Library rows and checkboxes selects ranges in visible sort order"() {
      await library()
      await page.getByLabel("Sort mods").selectOption("name")
      const selection = (name) => row(name).getByRole("checkbox")
      const click = (name, shiftKey = false) => row(name).getByText(name, { exact: true }).click({ modifiers: shiftKey ? ["Shift"] : [] })
      await click("Active Mod")
      await click("Base Mod", true)
      check(await selection("Active Mod").isChecked() && await selection("Addon Mod").isChecked() && await selection("Base Mod").isChecked(), "forward range includes endpoints and intermediate rows")
      await click("Active Mod", true)
      check(await selection("Addon Mod").isChecked() && await selection("Base Mod").isChecked(), "moving the range endpoint does not clear prior selections")
      await button("Clear selection").click()
      await selection("Folder Mod").click()
      await selection("Base Mod").click({ modifiers: ["Shift"] })
      equal(await Promise.all(["Base Mod", "Conflict Mod", "Folder Mod"].map((name) => selection(name).isChecked())), [true, true, true], "checkbox range works in reverse")
      check(!await selection("Addon Mod").isChecked() && !await selection("Off Mod").isChecked(), "outside reverse range remains unselected")
      await button("Clear selection").click()
      await click("Active Mod", true)
      check(await selection("Active Mod").isChecked(), "shift with no anchor selects just the target")
      await page.getByLabel("Search mods").fill("Mod")
      await page.getByLabel("Search mods").fill("Off")
      await click("Off Mod", true)
      check(await selection("Off Mod").isChecked(), "an anchor outside filtered results falls back to the target")
      await page.getByLabel("Search mods").fill("")
      await button("Clear selection").click()
      await click("Active Mod")
      await click("Base Mod", true)
      check(await selection("Addon Mod").isChecked(), "a new ordinary click establishes a new anchor")
    },
    async "Moonpool checks, verifies, and installs an update from Settings"() {
      await button("Settings").click()
      await button("Check for Moonpool updates").click()
      await seen("Moonpool is up to date.")
      await mock({ appUpdate: { version: "9.0.0", url: "https://github.com/superepicfuntime/MoonpoolModManager/releases/tag/v9.0.0", asset: { id: 1, name: "Moonpool.exe", size: 100 }, checksums: { id: 2, name: "SHA256SUMS.txt", size: 70 } } })
      await button("Check for Moonpool updates").click()
      await seen("Moonpool 9.0.0 is available")
      await mock({ failures: { download_app_update: "checksum mismatch" } })
      await button("Download update").click()
      await seen("checksum mismatch")
      await mock({ failures: {} })
      await button("Download update").click()
      await seen("Download verified. Restart to install the update.")
      await button("Restart and install").click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "install_app_update"))
      equal((await calls("install_app_update"))[0], { version: "9.0.0" }, "install version")
    },
    async "rows offer only the actions valid for their status"() {
      await library()
      await button("Review deployed changes", row("Folder Mod")).waitFor()
      const actions = (name) => row(name).getByRole("button").evaluateAll((items) => items.map((item) => item.getAttribute("aria-label")))
      equal(await actions("Active Mod"), ["Update to v1.1.0", "Edit", "Mod settings", "Versions", "Open staged folder", "Disable", "Remove"], "deployed mod")
      equal(await actions("Base Mod"), ["Deploy", "Edit", "Mod settings", "Versions", "Open staged folder", "Disable", "Remove"], "staged mod")
      equal(await actions("Off Mod"), ["Edit", "Mod settings", "Versions", "Open staged folder", "Enable", "Remove"], "disabled mod")
      await button("Edit", row("Folder Mod")).hover()
      const tooltip = page.locator("[data-radix-popper-content-wrapper] > div")
      await tooltip.waitFor()
      equal(await tooltip.evaluate((element) => getComputedStyle(element).backgroundColor), "rgb(32, 41, 54)", "tooltip uses the dark theme")
      equal(await actions("Folder Mod"), ["Open source folder", "Review source changes", "Review deployed changes", "Edit", "Mod settings", "Versions", "Open staged folder", "Disable", "Remove"], "folder mod")
    },
    async "status badges use compact indicators without wrapping"() {
      await library()
      const rows = (name) => row(name).locator('[data-slot="badge"]').evaluateAll((badges) => Object.values(Object.groupBy(badges, (badge) => Math.round(badge.getBoundingClientRect().top))).map((group) => group.length))
      await row("Folder Mod").getByRole("img", { name: "Dependency Issue" }).waitFor()
      equal(await rows("Folder Mod"), [4], "four badges stay in a single row")
      const update = row("Folder Mod").getByRole("img", { name: "Update Available" })
      equal(await update.count(), 1, "folder changes use the generic update badge")
      equal(await row("Folder Mod").getByRole("img", { name: "Source folder changed" }).count(), 0, "old folder badge is gone")
      await update.focus()
      await seen("Changed: folder.asi")
      check(await row("Folder Mod").getByText("Deployed", { exact: true }).isVisible(), "deployment status remains primary")
      equal(await rows("Active Mod"), [2], "two badges")
      equal(await rows("Off Mod"), [1], "one badge")
      const overlaps = await page.locator('td:has([data-slot="badge"])').evaluateAll((cells) => cells.filter((cell) => {
        const items = [...cell.querySelectorAll('[data-slot="badge"]'), cell.previousElementSibling].map((element) => element.getBoundingClientRect())
        return items.some((a, index) => items.slice(index + 1).some((b) => a.left < b.right - 1 && b.left < a.right - 1 && a.top < b.bottom - 1 && b.top < a.bottom - 1))
      }).map((cell) => cell.textContent))
      equal(overlaps, [], "overlapping badges")
    },
    async "compact status indicators keep the Library within the minimum window width"() {
      await page.setViewportSize({ width: 1040, height: 800 })
      await library()
      const status = row("Folder Mod").locator("td:nth-child(5)")
      const statusWidth = (await status.boundingBox()).width
      check(statusWidth < 180, `status column remains compact: ${statusWidth}`)
      const table = page.locator('[data-scroll-overlay="library-table"]')
      const overflow = await table.evaluate((element) => ({ width: element.clientWidth, scroll: element.scrollWidth, cells: [...element.querySelectorAll("thead th")].map((cell) => cell.getBoundingClientRect().width) }))
      check(overflow.scroll <= overflow.width + 1, `table does not need horizontal scrolling: ${JSON.stringify(overflow)}`)
    },
    async "folder updates share a single generic badge and folder errors stay distinct"() {
      await library()
      await page.evaluate(() => { const state = window.__MOCK__; state.updates.folder = { ...state.updates.active, repository: "owner/folder" }; state.mods.find((mod) => mod.id === "folder").repository = "owner/folder" })
      await button("Disable", row("Active Mod")).click()
      const badge = row("Folder Mod").getByRole("img", { name: "Update Available" })
      equal(await badge.count(), 1, "a folder and repository update show one badge")
      await page.evaluate(() => { window.__MOCK__.folders.folder = { ...window.__MOCK__.folders.folder, error: "source path is unavailable" } })
      await button("Check All Updates").click()
      await row("Folder Mod").getByRole("img", { name: "Source folder unavailable" }).waitFor()
      equal(await row("Folder Mod").getByRole("img", { name: "Update Available" }).count(), 1, "repository update is still visible")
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
    async "deployment conflicts offer each mod by name"() {
      await library()
      await page.evaluate(() => { window.__MOCK__.plans.conflict.files[0] = { ...window.__MOCK__.plans.conflict.files[0], status: "other_mod", owner: "active" } })
      await button("Deploy", row("Conflict Mod")).click()
      const resolution = dialog().getByLabel("Resolution for plugins/conflict.asi")
      await resolution.selectOption({ label: "Use Active Mod" })
      await resolution.selectOption({ label: "Use Conflict Mod" })
      await button("Apply deployment", dialog()).click()
      equal((await calls("apply_deployment"))[0].request.resolutions[0].action, "backup_replace", "new mod precedence is explicit")
    },
    async "deployment conflict winners apply to all files and individual overrides remain possible"() {
      await library()
      await page.evaluate(() => { const file = window.__MOCK__.plans.conflict.files[0]; window.__MOCK__.plans.conflict.files = [{ ...file, status: "other_mod", owner: "active" }, { ...file, destination: "plugins/second.asi", status: "other_mod", owner: "active" }] })
      await button("Deploy", row("Conflict Mod")).click()
      await button("Use Conflict Mod for all", dialog()).click()
      equal(await dialog().getByLabel("Resolution for plugins/conflict.asi").inputValue(), "backup_replace")
      equal(await dialog().getByLabel("Resolution for plugins/second.asi").inputValue(), "backup_replace")
      await dialog().getByLabel("Resolution for plugins/second.asi").selectOption("skip")
      await button("Apply deployment", dialog()).click()
      equal((await calls("apply_deployment"))[0].request.resolutions.map((item) => item.action), ["backup_replace", "skip"], "per-file override is retained")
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
    async "update all stages every selected mod and offers review for failures"() {
      await library()
      await page.evaluate(() => {
        const state = window.__MOCK__
        for (const id of ["base", "off"]) state.updates[id] = { ...state.updates.active, repository: `owner/${id}` }
        for (const id of ["base", "conflict"]) state.mods.find((mod) => mod.id === id).repository = `owner/${id}`
        state.updates.conflict = { ...state.updates.active, repository: "owner/conflict" }
        state.folders = {}
        state.failures = { stage_import: { base: "that version is already staged" } }
        state.editDestinations = { active: { "1.0.0": [{ path: "plugins/new.asi", destination: "plugins/new.asi" }] }, base: { "1.0.0": [{ path: "plugins/new.asi", destination: "plugins/new.asi" }] }, conflict: { "1.0.0": [{ path: "plugins/new.asi", destination: "plugins/new.asi" }] }, off: { "1.0.0": [{ path: "plugins/new.asi", destination: "plugins/new.asi" }] } }
      })
      await button("Disable", row("Folder Mod")).click()
      await button("Update All (4)").click()
      await button("Update 4 Mod(s)", dialog()).click()
      await seen("that version is already staged", dialog())
      await page.waitForTimeout(100)
      equal(await page.evaluate(() => window.__MOCK__.errors.filter((item) => item.message === "that version is already staged").length), 0, "bulk staging failure stays in the dialog without logging an Activity error")
      equal((await calls("stage_import")).map((call) => call.request.id), ["active", "base", "conflict", "off"], "attempted updates")
      equal(await dialog().getByText("Staged 1.1.0").count(), 1, "only staged mods are labeled staged")
      equal(await dialog().getByText("Updated 1.1.0; remains disabled").count(), 1, "disabled update remains disabled")
      equal(await dialog().getByText("Deployed 1.1.0").count(), 1, "deployed updates")
      await button("Review", dialog()).click()
      await dialog().getByRole("heading", { name: "Update: Base Mod" }).waitFor()
    },
    async "enabling skips the review unless a file conflicts"() {
      await library()
      await button("Enable", row("Off Mod")).click()
      await seen("Enabled Off Mod 1.0.0.")
      equal(await dialog().count(), 0, "review dialogs")
      equal((await calls("apply_deployment"))[0].request, { modId: "off", version: "1.0.0", resolutions: [] }, "enabled mod")
      await page.evaluate(() => { const state = window.__MOCK__; state.plans.off = state.plans.conflict })
      await button("Disable", row("Off Mod")).click()
      await button("Enable", row("Off Mod")).click()
      await dialog().getByLabel("Resolution for plugins/conflict.asi").waitFor()
      equal((await calls("apply_deployment")).length, 1, "conflicts are not applied")
    },
    async "enable all replaces disable all when nothing is enabled"() {
      await library()
      check(await button("Disable All").isEnabled(), "disable all should be offered first")
      await page.evaluate(() => { const state = window.__MOCK__; for (const mod of state.mods) mod.status = "disabled"; state.updates = {} })
      await button("Remove", row("Conflict Mod")).click()
      await button("Enable All").click()
      await seen("Enabled 5 mod(s).")
      equal((await calls("apply_deployment")).map((call) => call.request.modId), ["active", "base", "addon", "folder", "off"], "dependency order")
      check(await button("Disable All").isEnabled(), "disable all should return")
    },
    async "a failed action still rechecks the library"() {
      await library()
      const count = async () => (await Promise.all(["list_mods", "verify_deployments", "get_dependency_issues", "get_cached_updates"].map(calls))).map((items) => items.length)
      await page.waitForTimeout(200)
      const before = await count()
      await mock({ failures: { disable_mod: "the file is in use" } })
      await button("Disable", row("Active Mod")).click()
      await seen("the file is in use")
      await page.waitForTimeout(200)
      check((await count()).every((value, index) => value > before[index]), "every status should be read again")
    },
    async "a failed deployment shows its error without a review"() {
      await library()
      await mock({ failures: { apply_deployment: "the game file is in use" } })
      await button("Deploy", row("Base Mod")).click()
      await page.getByRole("alert").filter({ hasText: "in use" }).waitFor()
      equal(await dialog().count(), 0, "safe deployments do not open a review")
      check(await button("Deploy", row("Base Mod")).isEnabled(), "deploy should be retryable")
      await mock({ failures: {} })
      await button("Deploy", row("Base Mod")).click()
      await seen("Applied Base Mod 1.0.0.")
      equal((await calls("apply_deployment")).length, 2, "retry applied directly")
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
      await button("Disable 4 Mod(s)", dialog()).click()
      await seen(/Active Mod: plugins\/active\.asi was edited/, dialog())
    },
    async "edit saves identity, dependencies and destinations together"() {
      await library()
      await button("Edit", row("Base Mod")).click()
      await dialog().getByLabel("Deployment destination for base.asi").fill("plugins/renamed.asi")
      await dialog().getByLabel("Mod ID", { exact: true }).fill("renamed-base")
      await dialog().getByLabel("Dependency 1 mod ID").fill("active")
      await dialog().getByLabel("Dependency 1 minimum version").fill("1.0.0")
      await dialog().getByLabel("Dependency 1 maximum version").fill("2.0.0")
      await button("Save changes", dialog()).click()
      await seen(/Mod ID changed to renamed-base/, dialog())
      const [{ edit }] = await calls("save_mod_edit")
      equal([edit.modId, edit.id, edit.dependencies, edit.destinations], ["base", "renamed-base", { "1.0.0": [{ id: "active", range: ">=1.0.0, <=2.0.0" }] }, { "1.0.0": [{ path: "base.asi", destination: "plugins/renamed.asi" }] }], "edit")
      check(!("folderPath" in edit), "an unchanged source folder is not sent")
      await button("Save changes", dialog()).click()
      await page.waitForFunction(() => window.__MOCK__.calls.filter((call) => call.name === "save_mod_edit").length === 2)
      equal((await calls("save_mod_edit"))[1].edit, { ...edit, modId: "renamed-base", dependencies: {}, destinations: {} }, "second save only sends new changes")
    },
    async "dependency editor has no advanced option and preserves existing complex ranges"() {
      await mock({ editDependencies: { base: { "1.0.0": [{ id: "base-dep", range: "^1.0.0" }] } } })
      await library()
      await button("Edit", row("Base Mod")).click()
      const minimum = dialog().getByLabel("Dependency 1 minimum version")
      await minimum.waitFor()
      equal(await minimum.inputValue(), "", "complex range is not shown as a minimum")
      equal(await dialog().getByRole("button", { name: "Advanced range" }).count(), 0, "advanced option is absent")
      check((await minimum.getAttribute("title")).includes("^1.0.0"), "existing range is still discoverable")
      const optional = dialog().getByRole("checkbox", { name: "Dependency 1 optional" })
      check(await optional.evaluate((element) => element.classList.contains("appearance-none") && element.parentElement.querySelector("svg") !== null), "optional dependency uses the shared checkbox styling")
      await optional.check()
      check(await optional.isChecked(), "optional dependency can be checked")
      await dialog().getByLabel("Dependency 1 mod ID").fill("renamed-dep")
      await button("Save changes", dialog()).click()
      equal((await calls("save_mod_edit"))[0].edit.dependencies["1.0.0"], [{ id: "renamed-dep", range: "^1.0.0", optional: true }], "editing the ID preserves the existing range and optional flag")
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
    async "an update downloads, stages, and deploys an already deployed mod"() {
      await library()
      await mock({ editDestinations: { active: { "1.0.0": [{ path: "plugins/new.asi", destination: "plugins/new.asi" }] } } })
      await button("Update to v1.1.0", row("Active Mod")).click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "stage_import" || call.name === "apply_deployment"))
      if (await page.getByRole("heading", { name: "Review active-1.1.0.zip" }).count()) { await button("Stage mod").click(); await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "apply_deployment")) }
      equal((await calls("stage_import"))[0].request.id, "active", "mod ID")
      equal((await calls("apply_deployment"))[0].request, { modId: "active", version: "1.1.0", resolutions: [] }, "deployed update")
    },
    async "updates leave conflicts staged for explicit review"() {
      await library()
      await mock({ editDestinations: { active: { "1.0.0": [{ path: "plugins/new.asi", destination: "plugins/new.asi" }] } } })
      await mock({ plans: { active: { files: [{ destination: "plugins/active.asi", status: "unowned", owner: null, mode: "copy", existingHash: null, detail: "Unowned file", remove: false, excluded: false }], warnings: [] } } })
      await button("Update to v1.1.0", row("Active Mod")).click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "stage_import"))
      if (await page.getByRole("heading", { name: "Review active-1.1.0.zip" }).count()) await button("Stage mod").click()
      equal(await calls("apply_deployment"), [], "conflicts not automatically overwritten")
    },
    async "explicit update assets are remembered and future releases skip redundant review"() {
      const release = (version, offset) => ({ tag: `v${version}`, name: version, url: `https://github.com/owner/active/releases/v${version}`, prerelease: false, assets: [{ id: offset, name: `mod-v${version}-windows.zip`, url: `https://github.com/owner/active/windows.zip`, size: 10, supported: true, reason: null }, { id: offset + 1, name: `mod-v${version}-portable.zip`, url: `https://github.com/owner/active/portable.zip`, size: 10, supported: true, reason: null }] })
      await mock({ editDestinations: { active: { "1.0.0": [{ path: "plugins/new.asi", destination: "plugins/new.asi" }] } } })
      await page.evaluate((release) => { window.__MOCK__.updates.active = { repository: "owner/active", release, comparison: "newer" } }, release("1.1.0", 10))
      await library()
      await button("Check All Updates").click()
      await button("Update to v1.1.0", row("Active Mod")).click()
      await dialog().getByRole("button", { name: /windows\.zip/ }).click()
      await button("Download & Review", dialog()).click()
      await seen("Updated and deployed Active Mod 1.1.0.")
      equal((await calls("download_git"))[0].assetId, 10, "explicit first asset")
      await page.evaluate((release) => { window.__MOCK__.updates.active = { repository: "owner/active", release, comparison: "newer" } }, release("1.2.0", 20))
      await button("Check All Updates").click()
      await button("Update to v1.2.0", row("Active Mod")).click()
      await seen("Updated and deployed Active Mod 1.2.0.")
      equal((await calls("download_git"))[1].assetId, 20, "remembered platform asset selected in next version")
      equal(await dialog().count(), 0, "single remembered asset skips release review")
    },
    async "edit offers release review even when a single asset would update directly"() {
      await library()
      await button("Edit", row("Active Mod")).click()
      await button("Review releases", dialog()).click()
      await dialog().getByRole("heading", { name: "Update: Active Mod" }).waitFor()
      check(await button("Download & Review", dialog()).isVisible(), "release and asset selection remain accessible")
    },
    async "Library release review imports a manually downloaded update under its existing ID"() {
      await library()
      await mock({ picked: "D:\\mods\\download.zip", inspectionIdentity: { id: "different-id", name: "Different Name" }, editDependencies: { active: { "1.0.0": [{ id: "base", range: null }] } } })
      await button("Edit", row("Active Mod")).click()
      await button("Review releases", dialog()).click()
      await button("Import downloaded file", dialog()).click()
      await seen("Updating existing Library mod: Active Mod.")
      equal(await page.getByRole("textbox", { name: "Mod ID", exact: true }).inputValue(), "active", "explicit update context wins over archive ID")
      equal(await page.getByLabel("Dependency 1 mod ID").inputValue(), "base", "existing dependency is preserved")
      await button("Stage mod").click()
      await seen("Deployed Active Mod 1.1.0.")
      equal((await calls("stage_import"))[0].request.id, "active", "manual update is staged under the existing ID")
      equal((await calls("stage_import"))[0].request.dependencies, [{ id: "base", range: null }], "manual update retains dependencies")
    },
    async "a second deployment for the same mod is blocked while automatic deployment is active"() {
      await library()
      await mock({ delays: { apply_deployment: 900 } })
      const outcome = await page.evaluate(async () => {
        const { applyDeployment } = await import("/src/lib/deployment.ts")
        const first = applyDeployment({ modId: "base", version: "1.0.0", resolutions: [] })
        let duplicate = ""
        try { await applyDeployment({ modId: "BASE", version: "1.0.0", resolutions: [] }) } catch (error) { duplicate = error.message }
        await first
        return duplicate
      })
      check(outcome.includes("already being deployed"), "same mod cannot deploy twice")
      equal((await calls("apply_deployment")).length, 1, "only the first command reached the backend")
    },
    async "manual mod checks also check Moonpool updates"() {
      await seen("2 enabled")
      await page.waitForTimeout(100)
      const before = (await calls("check_app_update")).length
      await button("Check updates").click()
      await page.waitForFunction((count) => window.__MOCK__.calls.filter((call) => call.name === "check_app_update").length > count, before)
      await library()
      const libraryBefore = (await calls("check_app_update")).length
      await button("Check All Updates").click()
      await page.waitForFunction((count) => window.__MOCK__.calls.filter((call) => call.name === "check_app_update").length > count, libraryBefore)
    },
    async "dashboard checks supported manual mod sources alongside repositories"() {
      await page.evaluate(() => { window.__MOCK__.mods.push({ id: "website", name: "Website Mod", version: "1.0.0", source: "archive", status: "enabled", repository: null, sourceUrl: "https://gta6-mods.fr/en/example/", addedAt: "2026-01-01", loader: false }) })
      await button("Check updates").click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "check_mod_updates" && call.args.modId === "website"))
    },
    async "dashboard shows a short last check inside the Updates card"() {
      await mock({ checks: { active: { checkedAt: new Date().toISOString(), error: null } } })
      await button("Check updates").click()
      await page.waitForFunction(() => [...document.querySelectorAll('[data-slot="card"]')].some((card) => card.textContent.includes("Updates") && card.textContent.includes("Last checked:")))
      const card = page.locator('[data-slot="card"]').filter({ has: page.getByText("Updates", { exact: true }) })
      check(await card.getByText(/Last checked: \d/).isVisible(), "short timestamp is in Updates")
      check(await card.getByText(/Last checked:/).getAttribute("title").then((title) => title.includes("Last checked:")), "full timestamp remains available")
    },
    async "dashboard hides red update errors while preserving the summary and Activity history"() {
      const message = "Fair Races could not be checked"
      await mock({ checks: { active: { checkedAt: new Date().toISOString(), error: message } }, failures: { check_mod_updates: { active: message } } })
      await button("Check updates").click()
      await seen("Some checks failed")
      equal(await page.getByText(`Active Mod: ${message}`, { exact: true }).count(), 0, "red per-mod error is not shown")
      await page.waitForFunction((message) => window.__MOCK__.errors.some((item) => item.message === message && item.modId === "active"), message)
      await button("Activity").click()
      await seen(message)
    },
    async "folder review increments a duplicate parsed version"() {
      await mock({ inspectionVersion: "1.0.0", versionLists: { folder: [{ version: "1.0.0", status: "enabled", importedAt: "2026-01-01" }, { version: "1.0.0-1", status: "staged", importedAt: "2026-01-02" }] } })
      await library()
      await button("Review source changes", row("Folder Mod")).click()
      await seen("Review folder")
      equal(await page.getByRole("textbox", { name: "Version", exact: true }).inputValue(), "1.0.0-2", "duplicate parsed version and existing iterator are skipped")
      equal(await page.getByText(/A mod with this ID already exists/).count(), 0, "existing folder update does not warn about its own ID")
    },
    async "safe folder changes stage and deploy without manual review"() {
      await mock({ delays: { apply_deployment: 900 }, inspectionFiles: [{ path: "folder.asi", destination: "plugins/folder.asi", suggestedDestination: null, size: 10, sha256: "a", metadata: false, optional: false, autoExcluded: false, exclusionReason: null }] })
      await library()
      await button("Review source changes", row("Folder Mod")).click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "apply_deployment"))
      equal(await button("Review source changes", row("Folder Mod")).count(), 0, "stale folder badge is hidden while deployment is still running")
      await seen("Updated and deployed Folder Mod 2.0.0.")
      equal(await dialog().count(), 0, "known folder changes do not open manual review")
      equal((await calls("stage_import"))[0].request.id, "folder", "folder staged directly")
      equal((await calls("apply_deployment"))[0].request.modId, "folder", "folder deployed automatically")
      equal(await button("Review source changes", row("Folder Mod")).count(), 0, "stale folder badge is hidden for the new version")
    },
    async "native Git assets use standalone inspection"() {
      const release = { tag: "v2.0.0", name: "Native update", url: "https://github.com/owner/native/releases/v2.0.0", prerelease: false, assets: [{ id: 12, name: "native.asi", url: "https://github.com/owner/native/native.asi", size: 10, supported: true, reason: null }] }
      await mock({ repositoryRelease: release })
      await button("Add Mod", page.getByRole("navigation")).click()
      await page.getByRole("textbox", { name: "Git repository or mod page URL" }).fill("owner/native")
      await button("Check stable release").click()
      await button("Download & Review").click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "inspect_import" && call.args.source === "standalone"))
      equal((await calls("inspect_import"))[0].source, "standalone", "native asset is not treated as an archive")
    },
    async "explicit VISE updates stage the Windows asset without review"() {
      const release = { tag: "v2.0.0", name: "VISE 2", url: "https://github.com/letilav0/VISE/releases/v2.0.0", prerelease: false, assets: [{ id: 10, name: "VISE v2.0.0 for Windows.zip", url: "https://github.com/letilav0/VISE/windows.zip", size: 10, supported: true, reason: null }, { id: 11, name: "VISE v2.0.0 for Linux.zip", url: "https://github.com/letilav0/VISE/linux.zip", size: 10, supported: true, reason: null }] }
      await mock({ repositoryRelease: release })
      await button("Install VISE").click()
      await seen("Staged VISE 2.0.0. Deploy it from Library when ready.")
      equal((await calls("stage_import"))[0].request.id, "vise", "VISE staged directly")
      equal((await calls("download_git"))[0].assetId, 10, "Windows asset selected")
      equal(await dialog().count(), 0, "no review dialog")
    },
    async "Library VISE updates stage directly only when explicitly requested"() {
      const release = { tag: "v2.0.0", name: "VISE 2", url: "https://github.com/letilav0/VISE/releases/v2.0.0", prerelease: false, assets: [{ id: 10, name: "VISE v2.0.0 for Windows.zip", url: "https://github.com/letilav0/VISE/windows.zip", size: 10, supported: true, reason: null }] }
      await page.evaluate((release) => {
        window.__MOCK__.mods.push({ id: "vise", name: "VISE", version: "1.0.0", source: "archive", status: "enabled", repository: null, sourceUrl: null, addedAt: "2026-01-01", loader: true })
        window.__MOCK__.updates.vise = { repository: "letilav0/VISE", release, comparison: "newer" }
        window.__MOCK__.repositoryRelease = release
      }, release)
      await button("Check updates").click()
      await library()
      equal(await calls("stage_import"), [], "checking does not stage automatically")
      await button("Update to v2.0.0", row("VISE")).click()
      await seen(/Updated and deployed VISE/)
      equal((await calls("stage_import"))[0].request.id, "vise", "explicit update stages directly")
    },
    async "VISE remembers an explicitly selected asset for future updates"() {
      const release = { tag: "v2.0.0", name: "VISE 2", url: "https://github.com/letilav0/VISE/releases/v2.0.0", prerelease: false, assets: [{ id: 10, name: "VISE v2.0.0 for Windows.zip", url: "https://github.com/letilav0/VISE/windows.zip", size: 10, supported: true, reason: null }, { id: 11, name: "VISE v2.0.0 custom Windows.zip", url: "https://github.com/letilav0/VISE/custom.zip", size: 10, supported: true, reason: null }] }
      await mock({ repositoryRelease: release })
      await button("Settings").click()
      await button("Check Release").click()
      await button("Choose another asset").click()
      await page.getByRole("button", { name: /custom Windows/ }).click()
      await button("Download & Review").click()
      await seen("Staged VISE 2.0.0. Deploy it from Library when ready.")
      equal(await page.evaluate(() => localStorage.getItem("modmanager.vise-asset")), "vise {version} custom windows.zip", "asset pattern remembered")
      equal((await calls("download_git"))[0].assetId, 11, "explicit asset used")
    },
    async "update review rereads metadata and shows changed dependencies and exclusions"() {
      await mock({ delays: { plan_deployment: 1200 }, inspectionMetadata: { dependencies: [{ id: "new-base", range: ">=2.0.0" }], exclusions: ["docs/**"] }, editDependencies: { active: { "1.0.0": [{ id: "old-base", range: null }] } }, editExclusions: { active: ["old/**"] } })
      await library()
      await button("Update to v1.1.0", row("Active Mod")).click()
      await seen("Metadata changed: dependencies, exclusions. Review before staging.")
      equal(await page.getByLabel("Dependency 1 mod ID").inputValue(), "new-base", "new dependency from metadata")
      equal(await page.getByLabel("Dependency 1 minimum version").inputValue(), "2.0.0", "new minimum")
      equal(await page.getByLabel("Mod metadata exclusions").inputValue(), "docs/**", "new exclusions")
      await button("Stage mod").click()
      equal((await calls("stage_import"))[0].request.exclusions, ["docs/**"], "metadata exclusions staged")
      await seen("Deploying Active Mod 1.1.0 automatically…")
      equal(await page.getByRole("status").getByRole("button", { name: "Deploy", exact: true }).count(), 0, "automatic deployment does not offer another Deploy during planning")
      const duplicate = await page.evaluate(async () => { const { applyDeployment } = await import("/src/lib/deployment.ts"); try { await applyDeployment({ modId: "active", version: "1.1.0", resolutions: [] }); return "" } catch (error) { return error.message } })
      check(duplicate.includes("already being deployed"), "manual deployment is also blocked during automatic planning")
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "apply_deployment"))
      await seen("Deployed Active Mod 1.1.0.")
      equal(await page.getByRole("status").getByRole("button", { name: "Deploy", exact: true }).count(), 0, "automatically deployed notification does not offer Deploy again")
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
      await button("Deploy", row("New Mod")).click()
      await seen(/Applied New Mod 2\.0\.0/)
      equal(await dialog().count(), 0, "safe deployment from the staged message does not open a review")
      equal((await calls("discard_import")).length, 1, "discarded reviews")
      equal((await calls("stage_import"))[0].request.destinations.map((item) => item.destination), ["plugins/new.asi", null], "destinations")
    },
    async "metadata warnings do not block import review"() {
      await button("Add Mod",page.getByRole("navigation")).click()
      await mock({picked:"D:\\mods\\sample.zip",inspectionMetadataWarnings:["mods.json: unrecognized field ignored; continuing."]})
      await button("Archive Import a .zip, .vmod, .7z, or .rar archive.").click()
      await button("Choose archive").click()
      await seen("mods.json: unrecognized field ignored; continuing.")
      check(await button("Stage mod").isEnabled(),"metadata warning does not block staging")
    },
    async "compat options select optional native files explicitly"() {
      await button("Add Mod",page.getByRole("navigation")).click()
      await mock({picked:"D:\\mods\\sample.zip",inspectionCompatOptions:[{id:"library",name:"Optional library",description:"Adds features",default:false,files:["optional/*.asi"],destinations:{"optional/library.asi":"plugins/library.asi"}}],inspectionFiles:[{path:"optional/library.asi",destination:null,suggestedDestination:"plugins/library.asi",size:10,sha256:"a",metadata:false,optional:true,autoExcluded:true,exclusionReason:"Optional: library"}]})
      await button("Archive Import a .zip, .vmod, .7z, or .rar archive.").click()
      await button("Choose archive").click()
      await page.getByRole("checkbox",{name:"Optional library"}).check()
      equal(await page.getByRole("textbox",{name:"Destination for optional/library.asi"}).inputValue(),"plugins/library.asi","optional file uses compat destination")
    },
    async "a single Activity error can be cleared without clearing others"() {
      await mock({errors:[{id:1,source:"Library",message:"first",modId:null,createdAt:"2026-01-01",lastSeenAt:"2026-01-01",occurrences:1},{id:2,source:"Settings",message:"second",modId:null,createdAt:"2026-01-01",lastSeenAt:"2026-01-01",occurrences:1}]})
      await button("Activity").click()
      await button("Clear error 1").click()
      equal((await calls("clear_error")),[{id:1}],"only requested error cleared")
      await seen("second")
      equal(await page.getByText("first",{exact:true}).count(),0,"other error remains")
    },
    async "manual source URLs can be saved at import for archive and standalone mods"() {
      await button("Add Mod", page.getByRole("navigation")).click()
      await mock({ picked: "D:\\mods\\new.zip" })
      await page.getByRole("button", { name: /Archive Import/ }).click()
      await button("Choose archive").click()
      await page.getByRole("textbox", { name: "Manual source URL" }).fill("https://example.com/mod")
      await button("Stage mod").click()
      equal((await calls("stage_import"))[0].request.sourceUrl, "https://example.com/mod", "manual URL saved atomically")
      await row("New Mod").getByRole("link").waitFor()
    },
    async "manual downloads from a checked source reuse Library identity and dependencies"() {
      const source = "https://vise.website/mod/example"
      await mock({ mods: [{ id: "custom-id", name: "Existing Mod", version: "1.0.0", source: "archive", status: "staged", repository: null, sourceUrl: source, addedAt: "2026-01-01", loader: false }], repositoryRelease: { tag: "2.0.0", name: "Release", url: source, assets: [] }, picked: "D:\\mods\\download.zip", inspectionIdentity: { id: "different-archive-id", name: "Different Archive Name" }, editDependencies: { "custom-id": { "1.0.0": [{ id: "base", range: ">=1.0.0" }] } } })
      await button("Add Mod", page.getByRole("navigation")).click()
      await page.getByRole("textbox", { name: "Git repository or mod page URL" }).fill(source)
      await button("Check stable release").click()
      await button("Import downloaded file").click()
      await seen("Updating existing Library mod: Existing Mod.")
      equal(await page.getByRole("textbox", { name: "Mod ID", exact: true }).inputValue(), "custom-id", "checked source reuses the existing ID")
      equal(await page.getByRole("textbox", { name: "Version", exact: true }).inputValue(), "2.0.0", "checked version is used")
      equal(await page.getByLabel("Dependency 1 mod ID").inputValue(), "base", "previous dependencies are reused")
      await button("Stage mod").click()
      await seen("Mod Library")
      equal((await calls("stage_import"))[0].request.id, "custom-id", "stages under existing ID")
      equal((await calls("stage_import"))[0].request.dependencies, [{ id: "base", range: ">=1.0.0" }], "dependencies stay attached")
      equal((await calls("set_repository")).length, 0, "website is not linked as a Git repository")
      equal(await row("Existing Mod").count(), 1, "no duplicate Library row")
    },
    async "third-party mod safety notice is visible without blocking import"() {
      await button("Add Mod", page.getByRole("navigation")).click()
      await seen("Moonpool does not endorse or guarantee the safety of third-party mods or sources.")
      equal(await dialog().count(), 0, "notice is informational and non-blocking")
      await mock({ picked: "D:\\mods\\new.zip" })
      await page.getByRole("button", { name: /Archive Import/ }).click()
      await button("Choose archive").click()
      await seen("Moonpool does not endorse or guarantee the safety of third-party mods or sources.")
      check(await button("Stage mod").isEnabled(), "notice does not block staging")
    },
    async "automatic exclusions stay hidden unless revealed and explicit overrides remain visible"() {
      await button("Add Mod", page.getByRole("navigation")).click()
      await mock({ picked: "D:\\mods\\new", inspectionFiles: [
        { path: "plugins/mod.asi", destination: "plugins/mod.asi", suggestedDestination: null, size: 10, sha256: "a", metadata: false, optional: false, autoExcluded: false, exclusionReason: null },
        { path: "install.cmd", destination: null, suggestedDestination: null, size: 5, sha256: "b", metadata: false, optional: true, autoExcluded: true, automatic: true, exclusionReason: "installation script" },
        { path: "docs/logo.png", destination: "docs/logo.png", suggestedDestination: null, size: 5, sha256: "c", metadata: false, optional: false, autoExcluded: false, exclusionReason: null },
        { path: "manual.txt", destination: null, suggestedDestination: null, size: 5, sha256: "d", metadata: false, optional: true, autoExcluded: true, automatic: false, exclusionReason: "manual glob" },
      ] })
      await page.getByRole("button", { name: /Local folder/ }).click()
      await button("Choose folder").click()
      await seen("plugins/mod.asi")
      await seen("docs/logo.png")
      equal(await page.getByText("install.cmd", { exact: true }).count(), 0, "automatic script is hidden")
      await button("Show automatically excluded files (1)").click()
      await seen("install.cmd")
      const file = page.locator('[data-scroll-overlay="import-files"] > div').filter({ hasText: "install.cmd" })
      await file.getByRole("checkbox", { name: "Exclude", exact: true }).uncheck()
      await button("Hide automatically excluded files (1)").click()
      await seen("install.cmd")
      await button("Show excluded files (1)").click()
      await seen("manual.txt")
    },
    async "import destination controls wrap without squeezing the input at minimum width"() {
      await page.setViewportSize({ width: 1040, height: 680 })
      await button("Add Mod", page.getByRole("navigation")).click()
      await mock({ picked: "D:\\mods\\new", inspectionFiles: [
        { path: "plugins/mod.asi", destination: "plugins/mod.asi", suggestedDestination: "plugins/suggested.asi", size: 10, sha256: "a", metadata: false, optional: false, autoExcluded: false, exclusionReason: null },
      ] })
      await page.getByRole("button", { name: /Local folder/ }).click()
      await button("Choose folder").click()
      const input = page.getByRole("textbox", { name: "Destination for plugins/mod.asi" })
      await input.waitFor()
      const layout = await input.evaluate((element) => {
        const row = element.parentElement.getBoundingClientRect()
        const field = element.getBoundingClientRect()
        const controls = [...element.parentElement.children].map((item) => item.getBoundingClientRect())
        return { field: field.width, right: row.right, controls: controls.map((item) => item.right) }
      })
      check(layout.field >= 119 && layout.controls.every((right) => right <= layout.right + 1), `destination and controls remain usable: ${JSON.stringify(layout)}`)
    },
    async "config detection and manual overrides are available in import review"() {
      await button("Add Mod", page.getByRole("navigation")).click()
      await mock({ picked: "D:\\mods\\new", inspectionFiles: [
        { path: "plugins/rv_config.txt", destination: "plugins/rv_config.txt", suggestedDestination: null, size: 10, sha256: "a", metadata: false, optional: false, autoExcluded: false, exclusionReason: null },
        { path: "plugins/data.bin", destination: "plugins/data.bin", suggestedDestination: null, size: 10, sha256: "b", metadata: false, optional: false, autoExcluded: false, exclusionReason: null },
        { path: "scripts/.data/sample.ini", destination: "scripts/.data/sample.ini", suggestedDestination: null, size: 10, sha256: "c", metadata: false, optional: false, autoExcluded: false, exclusionReason: null },
      ] })
      await page.getByRole("button", { name: /Local folder/ }).click()
      await button("Choose folder").click()
      const auto = page.getByRole("checkbox", { name: "Configuration file: plugins/rv_config.txt" })
      const manual = page.getByRole("checkbox", { name: "Configuration file: plugins/data.bin" })
      const runtime = page.getByRole("checkbox", { name: "Configuration file: scripts/.data/sample.ini" })
      check(await auto.isChecked(), "RV Life config is detected")
      check(!await manual.isChecked(), "arbitrary file is not automatically a config")
      check(!await runtime.isChecked() && await runtime.isDisabled(), "VISE runtime data cannot be selected as configuration")
      await manual.check()
      await button("Stage mod").click()
      equal((await calls("stage_import"))[0].request.destinations.map((item) => [item.path, item.configOverride]), [["plugins/rv_config.txt", null], ["plugins/data.bin", true], ["scripts/.data/sample.ini", null]], "automatic and manual config decisions exclude VISE runtime data")
    },
    async "config overrides can be changed in the mod editor"() {
      await mock({ editDestinations: { base: { "1.0.0": [
        { path: "rv_config.txt", destination: "plugins/rv_config.txt", configOverride: null },
        { path: "data.bin", destination: "plugins/data.bin", configOverride: true },
      ] } } })
      await library()
      await button("Edit", row("Base Mod")).click()
      const auto = dialog().getByRole("checkbox", { name: "Configuration file: rv_config.txt" })
      const manual = dialog().getByRole("checkbox", { name: "Configuration file: data.bin" })
      check(await auto.isChecked() && await manual.isChecked(), "automatic and manual configs are shown")
      await auto.uncheck()
      await manual.uncheck()
      await button("Save changes", dialog()).click()
      equal((await calls("save_mod_edit"))[0].edit.destinations["1.0.0"].map((item) => [item.path, item.configOverride]), [["rv_config.txt", false], ["data.bin", null]], "explicit opt-out and reset to automatic")
    },
    async "configuration import reports missing files and manual deployment without deploying"() {
      await button("Settings").click()
      await mock({ picked: "D:\\backup.json", configurationResult: { applied: 1, missing: ["sample 1: missing.asi (staged file not found; re-import the version)"], deploymentPending: ["sample: deploy 1 manually"] } })
      await button("Import Configuration").click()
      await seen("Applied configuration to 1 mod(s).")
      await seen("sample 1: missing.asi (staged file not found; re-import the version)")
      await seen("Manual deployment actions")
      await seen("sample: deploy 1 manually")
      equal((await calls("import_configuration")).at(-1), { path: "D:\\backup.json", confirm: true }, "confirmed import")
      equal(await calls("apply_deployment"), [], "configuration import never deploys")
    },
    async "deployment profiles can be created and switched with confirmation"() {
      await button("Settings").click()
      await page.getByRole("textbox", { name: "Profile name" }).fill("Alternate")
      await page.getByRole("textbox", { name: "Profile runner" }).fill("D:\\game\\larp-launcher.exe")
      await button("Create profile").click()
      await page.getByLabel("Deployment profile", { exact: true }).locator("option").filter({ hasText: "Alternate" }).waitFor({ state: "attached" })
      await page.getByLabel("Deployment profile", { exact: true }).selectOption({ label: "Alternate" })
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "switch_profile"))
      equal((await calls("switch_profile")).at(-1), { id: 2, confirm: true }, "profile switch is confirmed")
      equal((await calls("save_profile")).at(-1).input.runner, "D:\\game\\larp-launcher.exe", "same runner is explicitly saved")
      await seen("Alternate · Active")
    },
    async "shareable mod lists compare entries without deploying"() {
      await mock({ picked: "D:\\mods.json", modList: [{ id: "sample", name: "Sample", version: "1.0.0", source: "owner/sample", status: "missing" }] })
      await button("Settings").click()
      await button("Import mod list").click()
      await seen("Sample · 1.0.0 · Not installed")
      equal(await calls("apply_deployment"), [], "importing a list does not deploy")
      check(await button("Open source").isVisible(), "public source remains accessible")
    },
    async "Settings cleans old versions and Dashboard warns when usage is significant"() {
      await button("Settings").click()
      await mock({ cleanupUsage: { totalBytes: 1073741824, currentBytes: 0, oldBytes: 1073741824, versions: [{ modId: "active", name: "Active Mod", version: "0.9.0", sizeBytes: 1073741824 }] } })
      await button("Dashboard").click()
      await button("Settings").click()
      await page.evaluate(() => window.dispatchEvent(new Event("focus")))
      await seen("1 GB in 1 removable old version(s); 1 GB staged in total.")
      await button("Dashboard").click()
      await page.evaluate(() => window.dispatchEvent(new Event("focus")))
      await seen("Old staged versions use 1 GB")
      await button("Settings").click()
      await button("Clean up old versions").click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "cleanup_old_versions"))
      equal((await calls("cleanup_old_versions")).at(-1), { confirm: true }, "cleanup confirmed")
      await seen("0 B in 0 removable old version(s); 0 B staged in total.")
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
      await mock({ failures: { save_game_launch: "Invalid game executable" } })
      await button("Save Launch Settings").click()
      await seen("Invalid game executable")
      await mock({ failures: {} })
      await button("Save Launch Settings").click()
      await seen("Game launch settings saved.")
      equal(await page.getByRole("alert").count(), 0, "launcher errors after a valid save")
      await page.getByLabel("Deployment strategy", { exact: true }).selectOption("copy")
      await button("Save Strategy").click()
      await seen("Deployment strategy saved.")
    },
    async "errors can be copied and logs opened from Settings"() {
      await button("Settings").click()
      await mock({ failures: { save_settings: "Invalid game folder: D:\\missing" } })
      await button("Save Folders").click()
      await button("Copy error").click()
      await seen("Copied")
      equal(await page.evaluate(() => window.__MOCK__.clipboard), "Invalid game folder: D:\\missing", "error copied with its path")
      await button("Open logs folder").click()
      equal((await calls("open_logs")).length, 1, "logs folder opened")
    },
    async "edit mod and Settings show sections without shortcuts and messages can be dismissed"() {
      await library()
      await button("Edit", row("Base Mod")).click()
      await dialog().getByRole("heading", { name: "Mod details" }).waitFor()
      for (const name of ["Mod details", "Sources", "Dependencies", "Deployment", "Exclusions"]) check(await dialog().getByRole("heading", { name }).isVisible(), `edit section ${name}`)
      equal(await dialog().getByRole("navigation").count(), 0, "no edit section shortcuts")
      await button("Close", dialog()).click()
      await button("Settings").click()
      await page.getByRole("heading", { name: "Folders", exact: true }).waitFor()
      for (const name of ["Folders", "Launch", "Deployment", "Mods & updates", "Integrations", "Backup & restore", "Troubleshooting"]) check(await page.getByRole("heading", { name }).isVisible(), `settings section ${name}`)
      equal(await page.getByRole("heading", { name: "Folders & launch" }).count(), 0, "combined folders and launch header removed")
      equal(await page.getByRole("navigation", { name: "Settings sections" }).count(), 0, "no settings section shortcuts")
      await button("Save Folders").click()
      await seen("Folders saved.")
      await button("Dismiss message", page.getByRole("status").filter({ hasText: "Folders saved." })).click()
      check(await page.getByText("Folders saved.").count() === 0, "success message dismissed")
      await mock({ failures: { save_settings: "Invalid folder" } })
      await button("Save Folders").click()
      await seen("Invalid folder")
      await button("Dismiss error").click()
      check(await page.getByRole("alert").count() === 0, "error dismissed")
    },
    async "setup wizard sits immediately before Save Folders and still opens"() {
      await button("Settings").click()
      const wizard = button("Run Setup Wizard")
      const save = button("Save Folders")
      const layout = await wizard.evaluate((element) => {
        const next = element.nextElementSibling
        const wizard = element.getBoundingClientRect()
        const save = next.getBoundingClientRect()
        return { sameRow: element.parentElement === next.parentElement && Math.abs(wizard.top - save.top) < 2, before: wizard.right <= save.left, label: next.textContent }
      })
      check(layout.sameRow && layout.before && layout.label === "Save Folders", "wizard is immediately before Save Folders in the same row")
      equal(await save.count(), 1, "one save action")
      await wizard.click()
      await dialog().getByRole("heading", { name: "Set up Moonpool Mod Manager" }).waitFor()
      await button("Skip for now", dialog()).click()
      await dialog().waitFor({ state: "detached" })
    },
    async "success messages clear on navigation and after eight seconds while errors remain"() {
      await button("Settings").click()
      await button("Save Folders").click()
      await seen("Folders saved.")
      await button("Library").click()
      await button("Settings").click()
      check(await page.getByText("Folders saved.").count() === 0, "navigation clears success")
      await button("Save Folders").click()
      await seen("Folders saved.")
      await mock({ failures: { save_game_launch: "Launcher failed" } })
      await button("Save Launch Settings").click()
      await seen("Launcher failed")
      await page.waitForTimeout(8100)
      check(await page.getByText("Folders saved.").count() === 0, "success expires after eight seconds")
      check(await page.getByRole("alert").getByText("Launcher failed").isVisible(), "error remains until dismissed or retry succeeds")
      await mock({ failures: {} })
      await button("Save Launch Settings").click()
      await seen("Game launch settings saved.")
      equal(await page.getByRole("alert").count(), 0, "successful retry clears the error")
    },
    async "Activity records errors after dismissal and can clear error history separately"() {
      await button("Settings").click()
      await mock({ failures: { save_settings: "Invalid game folder" } })
      await button("Save Folders").click()
      await seen("Invalid game folder")
      await page.waitForFunction(() => window.__MOCK__.errors.some((item) => item.message === "Invalid game folder"))
      await button("Dismiss error").click()
      await button("Activity").click()
      await seen("Invalid game folder")
      await page.getByRole("main").getByText("Settings", { exact: true }).waitFor()
      await button("Clear errors").click()
      equal((await calls("confirm_action")).at(-1), { message: "Clear the saved error history? This does not change your mods or clear successful activity.", title: "Clear error history?", okLabel: "Clear errors", cancelLabel: "Cancel" }, "themed confirmation retains its custom options")
      await seen("No errors recorded.")
      equal(await calls("clear_errors"), [{}], "only error history is cleared")
      check(await page.getByRole("main").getByText("Settings saved").filter({ visible: true }).isVisible(), "successful history remains")
    },
    async "new errors appear on the sidebar and expand with guidance in Activity"() {
      await button("Activity").click()
      await seen("No errors recorded.")
      check(await page.getByRole("main").getByText("Errors", { exact: true }).isVisible(), "empty error history remains visible")
      await button("Settings").click()
      await mock({ failures: { save_settings: "Game folder could not be opened" } })
      await button("Save Folders").click()
      await page.getByRole("alert").getByText("Game folder could not be opened").waitFor()
      await page.waitForFunction(() => document.querySelector("#activity-errors-description")?.textContent.includes("1 new error"))
      await button("Activity").click()
      await seen("Details & possible fixes")
      await seen("Check the folder paths in Settings and make sure they exist and are accessible.")
      equal(await page.locator("#activity-errors-description").count(), 0, "opening Activity marks errors read")
    },
    async "minor errors notify and remain in Activity without flagging the sidebar"() {
      await button("Settings").click()
      await mock({ failures: { save_settings: "Invalid game folder" } })
      await button("Save Folders").click()
      await seen("Invalid game folder")
      await page.waitForFunction(() => window.__MOCK__.errors.some((item) => item.message === "Invalid game folder" && item.minor))
      equal(await page.locator("#activity-errors-description").count(), 0, "minor input errors do not flag Activity")
      await button("Activity").click()
      await seen("Invalid game folder")
    },
    async "Activity can expand and collapse all saved error details"() {
      await mock({ errors: [
        { id: 2, source: "Library", message: "Second failure", modId: null, createdAt: "2026-01-02", lastSeenAt: "2026-01-02", occurrences: 1 },
        { id: 1, source: "Settings", message: "First failure", modId: null, createdAt: "2026-01-01", lastSeenAt: "2026-01-01", occurrences: 1 },
      ] })
      await button("Activity").click()
      await seen("Second failure")
      await button("Expand all").click()
      equal(await page.getByRole("main").locator("details[open]").count(), 2, "all errors expanded")
      await button("Collapse all").click()
      equal(await page.getByRole("main").locator("details[open]").count(), 0, "all errors collapsed")
    },
    async "feedback overlays do not shift Settings and stay inside dialogs"() {
      await button("Settings").click()
      const heading = page.getByRole("heading", { name: "Folders", exact: true })
      const before = (await heading.boundingBox()).y
      await mock({ failures: { save_settings: "Invalid game folder" } })
      await button("Save Folders").click()
      await seen("Invalid game folder")
      equal((await heading.boundingBox()).y, before, "global error does not shift the section")
      check(await page.getByRole("alert").evaluate((element) => element.parentElement.getAttribute("data-feedback-host") === "global" && getComputedStyle(element.parentElement.parentElement).position === "absolute"), "global error is anchored in the sidebar")
      const launch = await button("Launch Game").boundingBox()
      const feedback = await page.getByRole("alert").boundingBox()
      check(feedback.y + feedback.height <= launch.y, "feedback stays above Launch Game")
      await library()
      await mock({ versionLists: { active: [{ version: "1.0.0", status: "enabled", importedAt: "2026-01-01" }, { version: "0.9.0", status: "disabled", importedAt: "2025-12-01" }] } })
      await button("Versions", row("Active Mod")).click()
      await button("Remove old versions (1)", dialog()).click()
      await seen("Removed 1 staged version(s).", dialog())
      check(await dialog().getByRole("status").evaluate((element) => element.parentElement.getAttribute("data-feedback-host") === "modal"), "dialog feedback stays in the dialog")
    },
    async "sidebar notifications cap at two and expand long error details without losing copy"() {
      await button("Settings").click()
      const full = "Invalid game folder: D:\\very-long-directory-name\\another-long-directory-name\\game; check folder permissions"
      await mock({ failures: { save_settings: full } })
      await button("Save Folders").click()
      await button("Details").click()
      await page.getByRole("alert").getByText(full, { exact: true }).waitFor()
      await button("Copy error").click()
      await seen("Copied")
      equal(await page.evaluate(() => window.__MOCK__.clipboard), full, "copy retains the full error")
      await button("Less").click()
      await mock({ failures: { save_settings: full, save_game_launch: "Invalid launcher" } })
      await button("Save Launch Settings").click()
      await seen("Invalid launcher")
      await mock({ failures: { save_settings: full, save_game_launch: "Invalid launcher", check_app_update: "Moonpool update failed" } })
      await button("Check for Moonpool updates").click()
      await seen("Moonpool update failed")
      equal(await page.getByRole("alert").count(), 2, "only two notifications are visible")
      await button("Show 1 more").click()
      equal(await page.getByRole("alert").count(), 3, "additional errors remain accessible")
      await button("Show fewer").click()
      equal(await page.getByRole("alert").count(), 2, "notifications can be collapsed again")
    },
    async "failed Settings saves offer Revert for the last saved values"() {
      await button("Settings").click()
      await mock({ failures: { save_settings: "Invalid game folder" } })
      await page.getByRole("textbox", { name: "Game folder" }).fill("D:\\invalid")
      await button("Save Folders").click()
      await seen("Invalid game folder")
      await button("Revert").click()
      equal(await page.getByRole("textbox", { name: "Game folder" }).inputValue(), "D:\\game", "folder draft restored")
      equal(await page.getByRole("alert").count(), 0, "revert clears the current error")
      await mock({ failures: { save_game_launch: "Invalid launcher" } })
      await page.getByRole("textbox", { name: "Game executable or Steam URL" }).fill("D:\\invalid.exe")
      await page.getByRole("textbox", { name: "Game launch arguments" }).fill("--invalid")
      await button("Save Launch Settings").click()
      await seen("Invalid launcher")
      await button("Revert").click()
      equal(await page.getByRole("textbox", { name: "Game executable or Steam URL" }).inputValue(), "", "saved launcher restored")
      equal(await page.getByRole("textbox", { name: "Game launch arguments" }).inputValue(), "", "saved launch arguments restored")
    },
    async "setup wizard reports failed folder saves and can revert them"() {
      await button("Settings").click()
      await button("Run Setup Wizard").click()
      await dialog().getByRole("textbox", { name: "Wizard staging folder" }).fill("D:\\invalid")
      await button("Next", dialog()).click()
      await button("Next", dialog()).click()
      await mock({ failures: { save_settings: "Invalid staging folder" } })
      await button("Finish setup", dialog()).click()
      await seen("Invalid staging folder", dialog())
      await button("Revert", dialog()).click()
      equal((await calls("save_settings")).length, 1, "revert does not save again")
      await button("Back", dialog()).click()
      await button("Back", dialog()).click()
      equal(await dialog().getByRole("textbox", { name: "Wizard staging folder" }).inputValue(), "D:\\stage", "wizard restores saved staging")
    },
    async "failed mod edits offer Revert without changing the saved mod"() {
      await library()
      await button("Edit", row("Base Mod")).click()
      await dialog().getByRole("textbox", { name: "Display name" }).fill("Unsaved name")
      await dialog().getByRole("textbox", { name: "Mod ID", exact: true }).fill("invalid")
      await mock({ failures: { save_mod_edit: "invalid mod edit" } })
      await button("Save changes", dialog()).click()
      await seen("invalid mod edit", dialog())
      await button("Revert", dialog()).click()
      equal(await dialog().getByRole("textbox", { name: "Display name" }).inputValue(), "Base Mod", "name restored")
      equal(await dialog().getByRole("textbox", { name: "Mod ID", exact: true }).inputValue(), "base", "ID restored")
      equal(await dialog().getByRole("alert").count(), 0, "mod edit error dismissed by revert")
    },
    async "release assets hide the identity callout until the repository or source changes"() {
      await button("Add Mod", page.getByRole("navigation")).click()
      await seen("Review Mod Identity")
      await mock({ repositoryRelease: { tag: "v1.0.0", name: "Release", url: "https://github.com/owner/repo/releases/v1.0.0", prerelease: false, assets: [{ id: 1, name: "mod.zip", url: "https://github.com/owner/repo/mod.zip", size: 10, supported: true, reason: null }] } })
      const repository = page.getByRole("textbox", { name: "Git repository or mod page URL" })
      await repository.fill("owner/repo")
      await button("Check stable release").click()
      await seen("mod.zip")
      equal(await page.getByText("Review Mod Identity").count(), 0, "identity callout hidden with release assets")
      const manual = await button("Import downloaded file").boundingBox()
      const download = await button("Download & Review").boundingBox()
      const actions = await page.locator("[data-release-actions]").boundingBox()
      check(manual && download && actions && manual.y + manual.height <= download.y && Math.abs(download.x + download.width - actions.x - actions.width) <= 2, "manual import is an asset-style row above the right-aligned default action")
      await repository.fill("owner/other")
      await seen("Review Mod Identity")
      await button("Check stable release").click()
      await seen("mod.zip")
      await button("Archive Import a .zip, .vmod, .7z, or .rar archive.").click()
      await seen("Review Mod Identity")
    },
    async "supported mod websites check releases and retain their source"() {
      await button("Add Mod", page.getByRole("navigation")).click()
      await button(/Git repository or mod page/).click()
      const source = "https://gta6-mods.fr/example/"
      await mock({ repositoryRelease: { tag: "v1.0.0", name: "Release", url: source, prerelease: false, assets: [{ id: 0, name: "mod.zip", url: source, size: 10, supported: true, reason: null }] } })
      await page.getByRole("textbox", { name: "Git repository or mod page URL" }).fill(source)
      await button("Check stable release").click()
      equal((await calls("check_repository")).at(-1), { repository: source }, "website URL is checked")
      await seen("mod.zip")
      await button("Download & Review").click()
      await page.getByRole("textbox", { name: "Manual source URL" }).waitFor()
      equal(await page.getByRole("textbox", { name: "Manual source URL" }).inputValue(), source, "website remains available as a manual source")
    },
    async "release assets hide Linux builds and show runner compatibility"() {
      await button("Add Mod",page.getByRole("navigation")).click()
      await button(/Git repository or mod page/).click()
      await mock({repositoryRelease:{tag:"v1.0.0",name:"Release",url:"https://github.com/owner/repo",runners:["Tequila"],assets:[{id:1,name:"mod-linux.zip",url:"https://github.com/owner/repo/linux",size:10,supported:true,reason:null},{id:2,name:"mod-win64.zip",url:"https://github.com/owner/repo/windows",size:10,supported:true,reason:null}]}})
      await page.getByRole("textbox",{name:"Git repository or mod page URL"}).fill("owner/repo")
      await button("Check stable release").click()
      await seen("mod-win64.zip")
      equal(await page.getByText("mod-linux.zip",{exact:true}).count(),0,"Linux asset is hidden")
      equal(await page.getByRole("img",{name:"Confirmed for LARP"}).count(),0,"a nonmatching runner is not shown")
      equal(await page.getByText(/not confirmed|not listed|runners listed/i).count(),0,"unconfirmed release compatibility is hidden")
    },
    async "VISE linked Git releases are downloaded and saved as repositories"() {
      await button("Add Mod", page.getByRole("navigation")).click()
      await button(/Git repository or mod page/).click()
      const source = "https://vise.website/mod/ultimate-realistic-gun-sounds"
      const repository = "https://github.com/kisskk7645-cmyk/GTA6-Ultimate-Realistic-Gun-Sounds"
      await mock({ repositoryRelease: { tag: "v1.0", name: "Gun Sounds", url: repository, repository, prerelease: false, assets: [{ id: 12, name: "mod.zip", url: repository, size: 10, supported: true, reason: null }] } })
      await page.getByRole("textbox", { name: "Git repository or mod page URL" }).fill(source)
      await button("Check stable release").click()
      await seen(`Git repository: ${repository}`)
      await button("Download & Review").click()
      equal((await calls("download_git")).at(-1).repository, repository, "download uses discovered Git repository")
      await button("Stage mod").click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "set_repository"))
      equal((await calls("set_repository")).at(-1).repository, repository, "discovered Git repository is linked")
    },
    async "LibertyCity imports allow a manual version when the page omits it"() {
      await button("Add Mod", page.getByRole("navigation")).click()
      await button(/Git repository or mod page/).click()
      const source = "https://libertycity.net/files/gta-6/250733-fair-races.html"
      await mock({ repositoryRelease: { tag: "", name: "Fair Races", url: source, prerelease: false, assets: [{ id: 0, name: "fair-races.zip", url: source, size: 10, supported: true, reason: null }] }, inspectionVersion: "" })
      await page.getByRole("textbox", { name: "Git repository or mod page URL" }).fill(source)
      await button("Check stable release").click()
      await seen("This page does not list a version. Enter it during import review.")
      await button("Download & Review").click()
      const version = page.getByRole("textbox", { name: "Version", exact: true })
      await version.waitFor()
      equal(await version.inputValue(), "", "missing version is left for the user")
      await version.fill("1.0.0")
      check(await button("Stage mod").isEnabled(), "user can stage after entering the version")
    },
    async "old versions are removed together and the selected and enabled versions are kept"() {
      await library()
      await mock({ versionLists: { active: [
        { version: "1.0.0", status: "enabled", importedAt: "2026-01-01", sizeBytes: 1024 },
        { version: "0.9.0", status: "disabled", importedAt: "2025-12-01", sizeBytes: 2048 },
        { version: "0.8.0", status: "staged", importedAt: "2025-11-01", sizeBytes: 4096 },
      ] } })
      await button("Versions", row("Active Mod")).click()
      await seen("Old versions available to remove: 6 KB in staged payloads.", dialog())
      await page.getByLabel("Staged version").selectOption("0.9.0")
      await button("Remove old versions (1)", dialog()).click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "remove_version"))
      equal((await calls("plugin:dialog|message")).length, 1, "one bulk confirmation")
      check((await calls("plugin:dialog|message"))[0].message.includes("0.9.0, 1.0.0"), "confirmation identifies both protected versions")
      equal((await calls("remove_version")), [{ modId: "active", version: "0.8.0", confirm: true }], "only other version removed")
      check(await page.evaluate(() => window.__MOCK__.calls.findIndex((call) => call.name === "plugin:dialog|message") < window.__MOCK__.calls.findIndex((call) => call.name === "remove_version")), "confirmation precedes removal")
      await seen("Removed 1 staged version(s).", dialog())
      check(await button("Remove old versions (0)", dialog()).isDisabled(), "no remaining candidates")
      await button("Dismiss message", dialog()).click()
      check(await dialog().getByText("Removed 1 staged version(s).").count() === 0, "version notice dismissed")
    },
    async "bulk version cleanup supports cancellation and reports partial failures"() {
      await library()
      await mock({ confirm: false, versionLists: { active: [
        { version: "1.0.0", status: "enabled", importedAt: "2026-01-01" },
        { version: "0.9.0", status: "disabled", importedAt: "2025-12-01" },
        { version: "0.8.0", status: "staged", importedAt: "2025-11-01" },
      ] } })
      await button("Versions", row("Active Mod")).click()
      await button("Remove old versions (2)", dialog()).click()
      await page.waitForFunction(() => window.__MOCK__.calls.some((call) => call.name === "plugin:dialog|message"))
      await page.locator("[data-confirmation-dialog]").waitFor({ state: "hidden" })
      equal(await calls("remove_version"), [], "cancel leaves all versions")
      await mock({ confirm: true, failures: { remove_version: { "0.9.0": "cannot remove" } } })
      await button("Remove old versions (2)", dialog()).click()
      await seen("0.9.0: cannot remove", dialog())
      await seen("Removed 1 staged version(s).", dialog())
      check(await button("Remove old versions (1)", dialog()).isEnabled(), "failed version can be retried")
      equal((await calls("remove_version")).map((call) => call.version), ["0.9.0", "0.8.0"], "cleanup continues after a failure")
    },
    async "update checks show last checked and per-repository failures"() {
      await mock({ failures: { check_mod_updates: { active: "GitHub unavailable" } } })
      await button("Check updates").click()
      await seen("Some checks failed")
      equal(await page.getByText("Active Mod: GitHub unavailable", { exact: true }).count(), 0, "dashboard does not show red per-mod errors")
      await seen(/Last checked:/)
      await library()
      const indicator = row("Active Mod").getByRole("img", { name: "Update check failed" })
      await indicator.waitFor()
      await indicator.focus()
      await seen("GitHub unavailable", page.locator("[data-radix-popper-content-wrapper]"))
      await mock({ failures: {} })
      await button("Check All Updates").click()
      await indicator.waitFor({ state: "detached" })
      await mock({ failures: { check_mod_updates: { active: "GitHub unavailable" } } })
      await button("Check All Updates").click()
      await seen("Active Mod: GitHub unavailable")
    },
    async "individual update failures are logged but Library bulk checks are not"() {
      const message = "This mod page does not list a version"
      await mock({ failures: { check_mod_updates: { active: message } } })
      await library()
      await button("Edit", row("Active Mod")).click()
      await button("Check updates", dialog()).click()
      await seen(message, dialog())
      await page.waitForFunction((message) => window.__MOCK__.errors.filter((item) => item.message === message && item.modId === "active").length === 1, message)
      await button("Close", dialog()).click()
      await page.evaluate(() => { window.__MOCK__.errors = [] })
      await button("Check All Updates").click()
      await seen(`Active Mod: ${message}`)
      await page.waitForTimeout(100)
      equal(await page.evaluate((message) => window.__MOCK__.errors.filter((item) => item.message === message || item.message === `Active Mod: ${message}`).length, message), 0, "bulk check failure is visible but does not log an Activity error")
      await button("Activity").click()
      await seen("No errors recorded.")
    },
    async "native and browser drops open imports without bypassing review"() {
      await library()
      await page.evaluate(() => window.__MOCK__.emit("tauri://drag-enter", { paths: ["D:\\mods\\mod.zip"], position: { x: 0, y: 0 } }))
      await seen("Drop one mod archive, folder, .asi, or .dll to review it")
      await page.evaluate(() => window.__MOCK__.emit("tauri://drag-drop", { paths: ["D:\\mods\\mod.zip"], position: { x: 0, y: 0 } }))
      await seen("Review mod.zip")
      equal((await calls("classify_import_path"))[0], { path: "D:\\mods\\mod.zip" }, "native drop classified")
      equal(await calls("stage_import"), [], "drop only inspects")
      await button("Discard").click()
      await page.evaluate(() => {
        const file = new File(["mod"], "folder"); Object.defineProperty(file, "path", { value: "D:\\mods\\folder" })
        const data = new DataTransfer(); data.items.add(file)
        document.querySelector("main").dispatchEvent(new DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer: data }))
      })
      await seen("Review folder")
      equal((await calls("classify_import_path"))[1], { path: "D:\\mods\\folder" }, "browser drop classified")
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
      equal((await count()).map((value, index) => value - before[index]), [1, 1], "rapid focus checks share one scan without queueing another")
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
    async "overlay scrollbars stay inside rounded window and dialog edges"() {
      await page.setViewportSize({ width: 1040, height: 680 })
      await button("Settings").click()
      await page.getByRole("heading", { name: "Folders", exact: true }).waitFor()
      await page.waitForFunction(() => document.scrollingElement.scrollHeight > innerHeight)
      await page.evaluate(() => { window.scrollTo(0, 0); document.documentElement.scrollTop = 1 })
      await page.waitForFunction(() => document.querySelector('[data-scrollbar-key="page-y"]')?.style.opacity === "1")
      const root = await page.locator('[data-scrollbar-key="page-y"]').evaluate((element) => {
        const track = element.getBoundingClientRect()
        const thumb = element.firstElementChild.getBoundingClientRect()
        return { top: track.top, bottom: innerHeight - track.bottom, thumbTop: thumb.top, thumbBottom: innerHeight - thumb.bottom }
      })
      check(root.top >= 12 && root.bottom >= 12 && root.thumbTop >= 12, `page track clears rounded corners: ${JSON.stringify(root)}`)
      await page.evaluate(() => window.scrollTo(0, document.documentElement.scrollHeight))
      await page.waitForFunction(() => {
        const element = document.querySelector('[data-scrollbar-key="page-y"]')
        return element && Math.abs(element.firstElementChild.getBoundingClientRect().bottom - element.getBoundingClientRect().bottom) < 1
      })
      await button("Changelog").click()
      const modal = dialog()
      await modal.getByRole("heading", { name: "Changelog" }).waitFor()
      await page.waitForFunction(() => document.querySelector('[data-scrollbar-key="modal-y"]'))
      const inset = await page.locator('[data-scrollbar-key="modal-y"]').evaluate((element) => {
        const rect = element.getBoundingClientRect()
        const modal = document.querySelector('[data-scroll-overlay="modal"]').getBoundingClientRect()
        return { top: rect.top - modal.top, bottom: modal.bottom - rect.bottom }
      })
      check(inset.top >= 10 && inset.bottom >= 10, `dialog track clears rounded corners: ${JSON.stringify(inset)}`)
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
      await page.goto(base, { timeout: 15000 })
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
