// Stateful stand-in for the Rust commands. Load it before the application starts.
// Tests reach it through window.__MOCK__; no real catalog or files are touched.
(() => {
  const clone = (value) => JSON.parse(JSON.stringify(value))
  const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms))
  const file = (destination, extra = {}) => ({ destination, status: "ready", owner: null, mode: "hard_link", existingHash: null, detail: "Destination is clear.", remove: false, excluded: false, changed: true, ...extra })
  const mod = (id, name, status, extra = {}) => ({ id, name, version: "1.0.0", source: "archive", status, repository: null, sourceUrl: null, addedAt: "2026-01-01T00:00:00.000Z", loader: false, settingsAvailable: id === "active", ...extra })
  const release = { tag: "v1.1.0", name: "1.1.0", url: "https://github.com/owner/active/releases/v1.1.0", prerelease: false, assets: [{ id: 7, name: "active-1.1.0.zip", url: "https://github.com/owner/active/a.zip", size: 1024, supported: true, reason: null }] }
  const callbacks = new Map()
  let callbackId = 0

  const state = {
    settings: { stagingPath: "D:\\stage", gamePath: "D:\\game" },
    strategy: "auto",
    exclusions: ["**/*.bak"],
    mods: [
      mod("active", "Active Mod", "enabled", { repository: "owner/active" }),
      mod("addon", "Addon Mod", "staged"),
      mod("base", "Base Mod", "staged"),
      mod("conflict", "Conflict Mod", "staged"),
      mod("folder", "Folder Mod", "enabled", { source: "folder" }),
      mod("off", "Off Mod", "disabled"),
    ],
    plans: {
      addon: { files: [file("plugins/addon.asi")], warnings: [{ id: "base", range: null, status: "unavailable", detail: "The dependency is installed but has not been deployed." }] },
      conflict: { files: [
        file("plugins/conflict.asi", { status: "unowned", existingHash: "abc", detail: "An unowned file already exists." }),
        file("docs/readme.txt", { status: "excluded", excluded: true, changed: false, detail: "Automatically excluded: documentation." }),
      ], warnings: [] },
    },
    verification: { active: [], folder: ["plugins/folder.asi: managed file is missing"] },
    issues: { addon: [{ id: "base", range: null, status: "unavailable", detail: "The dependency is installed but has not been deployed." }], folder: [{ id: "missing", range: null, status: "missing", detail: "The dependency is not installed." }] },
    dependencies: { addon: [{ id: "base", range: null }], folder: [{ id: "missing", range: null }] },
    ownership: [],
    inspectionFiles: null,
    editDestinations: {},
    modSettings: {},
    preferredSettings: {},
    autoMergeSettings: {},
    configBadges: {},
    configBackups: {},
    rollbackCandidates: [],
    modList: [],
    editDependencies: {},
    editExclusions: {},
    versionLists: {},
    inspectionMetadata: null,
    inspectionMetadataWarnings: [],
    inspectionCompatOptions: [],
    inspectionIdentity: null,
    inspectionVersion: "2.0.0",
    loaderVersion: "2.0.0",
    folders: { folder: { path: "D:\\mods\\folder", version: "1.0.0", changed: ["folder.asi"], added: [], removed: [], suggestedVersion: "1.0.0-1", error: null } },
    staging: { folder: [{ relative: "folder.asi", destination: "plugins/folder.asi", status: "changed", expectedHash: "aaa", currentHash: "bbb" }] },
    updates: { active: { repository: "owner/active", release, comparison: "newer" } },
    checks: {},
    listeners: {},
    clipboard: "",
    history: [
      { id: 2, modId: "active", action: "mod_enabled", detail: "Enabled active 1.0.0", createdAt: "2026-01-02T00:00:00.000Z" },
      { id: 1, modId: null, action: "settings_saved", detail: "Updated staging and game folders", createdAt: "2026-01-01T00:00:00.000Z" },
    ],
    snapshot: null,
    errors: [],
    delays: {},
    failures: {},
    confirm: true,
    picked: null,
    appUpdate: null,
    appUpdateError: null,
    repositoryRelease: null,
    discoveryResults: null,
    configurationResult: { applied: 0, missing: [], deploymentPending: [] },
    launchCritical: false,
    launchRunning: false,
    launchStarting: false,
    cleanupUsage: { totalBytes: 0, currentBytes: 0, oldBytes: 0, versions: [] },
    profiles: [{ id: 1, name: "Default", gamePath: "D:\\game", runner: "D:\\game\\larp-launcher.exe", configuredRunner: null, active: true, modCount: 0 }],
    calls: [],
  }
  const find = (id) => state.mods.find((item) => item.id === id)
  const versions = (id) => state.versionLists[id] ?? [{ version: find(id).version, status: find(id).status, importedAt: "2026-01-01T00:00:00.000Z" }, ...(id === "active" ? [{ version: "0.9.0", status: "disabled", importedAt: "2025-12-01T00:00:00.000Z" }] : [])]

  const commands = {
    get_settings: () => state.settings,
    discover_mods: ({ query, page, source }) => state.discoveryResults?.[`${query}:${page}:${source}`] ?? state.discoveryResults?.default ?? ({ mods: query && source === "GTA6-Mods.io" ? [{ id: page === 1 ? "sixmods:pad-remap" : "sixmods:pad-remap-next", name: page === 1 ? "Pad Remap" : "Pad Remap - page 2", summary: "Controller remapping", source: "GTA6-Mods.io", url: page === 1 ? "https://gta6-mods.io/mods/pad-remap" : "https://gta6-mods.io/mods/pad-remap-next", version: "0.1.0", category: "scripts" }] : query && source !== "Git repositories" ? [{ id: page === 1 ? "vise:casino" : "vise:casino-next", name: page === 1 ? "Diamond Casino" : "Diamond Casino - page 2", summary: "Casino mod", source: "VISE", url: page === 1 ? "https://vise.website/mod/diamond-casino" : "https://vise.website/mod/diamond-casino-next", version: "0.4.0", category: "scripts" }] : [], errors: [], hasMore: Boolean(query && page === 1 && source !== "Git repositories") }),
    get_profiles: () => state.profiles,
    save_profile: ({ id, input }) => { const existing = state.profiles.find((item) => item.id === id); if (existing) return Object.assign(existing, { name: input.name, gamePath: input.gamePath, configuredRunner: input.runner ?? null, runner: input.runner ?? existing.runner }); const profile = { id: Math.max(...state.profiles.map((item) => item.id)) + 1, name: input.name, gamePath: input.gamePath ?? "D:\\game", runner: input.runner ?? "D:\\game\\larp-launcher.exe", configuredRunner: input.runner ?? null, active: false, modCount: 0 }; state.profiles.push(profile); return profile },
    switch_profile: ({ id }) => { state.profiles.forEach((item) => { item.active = item.id === id }); return [] },
    remove_profile: ({ id }) => { state.profiles = state.profiles.filter((item) => item.id !== id) },
    open_logs: () => null,
    classify_import_path: ({ path }) => { const extension = path.split(/[\\/]/).pop().split(".").pop().toLowerCase(); if (["zip","vmod","7z","rar"].includes(extension)) return "archive"; if (["asi","dll"].includes(extension)) return "standalone"; if (extension === "txt") throw { code: "mock", message: "unsupported drop" }; return "folder" },
    check_app_update: () => state.appUpdate,
    get_app_update_error: () => state.appUpdateError,
    download_app_update: () => null,
    install_app_update: () => null,
    save_settings: ({ settings }) => (state.settings = settings),
    get_setup_attention: () => false,
    get_strategy: () => state.strategy,
    set_strategy: ({ strategy }) => (state.strategy = strategy),
    import_configuration: () => state.configurationResult,
    get_exclusions: () => ({ global: state.exclusions, modPatterns: [] }),
    set_exclusions: ({ patterns }) => { state.exclusions = patterns },
    get_game_launch: () => ({ target: "D:\\game\\larp-launcher.exe", configuredTarget: null, arguments: "", detected: true, available: true, running: state.launchRunning, launching: state.launchStarting, deploying: false, critical: state.launchCritical, error: null }),
    launch_game: () => null,
    github_auth_status: () => ({ available: true, authenticated: false, login: null, source: null }),
    get_dashboard: () => ({ mods: state.mods.length, enabled: state.mods.filter((item) => item.status === "enabled").length, recent: state.history, snapshot: state.snapshot ?? [] }),
    get_history: ({ modId }) => state.history.filter((item) => !modId || item.modId === modId),
    get_errors: () => state.errors,
    record_error: ({ source, message, modId, minor }) => {
      const existing = state.errors.find((item) => item.message === message && item.modId === modId && (item.source === source || (modId && ["Updates", "Library", "Edit Mod", "Library updates"].includes(source) && ["Updates", "Library", "Edit Mod", "Library updates"].includes(item.source))))
      if (existing) { existing.occurrences++; existing.lastSeenAt = new Date().toISOString(); existing.minor = minor }
      else state.errors.unshift({ id: state.errors.length + 1, source, message, modId, minor, createdAt: new Date().toISOString(), lastSeenAt: new Date().toISOString(), occurrences: 1 })
    },
    clear_errors: () => { state.errors = [] },
    clear_error: ({id}) => { state.errors=state.errors.filter((item)=>item.id!==id) },
    list_mods: () => state.mods.map((item) => ({ ...item, newConfigDefaults: Boolean(state.configBadges[item.id]) })),
    open_mod_folder: () => null,
    get_versions: ({ modId }) => versions(modId),
    rollback_candidates: ({ modId }) => state.rollbackCandidates.filter((item) => !modId || item.modId === modId),
    rollback_mods: ({ modId }) => ({ applied: state.rollbackCandidates.filter((item) => !modId || item.modId === modId).map((item) => item.modId), failures: [] }),
    export_mod_list: () => null,
    import_mod_list: () => state.modList,
    cleanup_usage: () => state.cleanupUsage,
    cleanup_old_versions: () => { state.cleanupUsage = { totalBytes: state.cleanupUsage.currentBytes, currentBytes: state.cleanupUsage.currentBytes, oldBytes: 0, versions: [] }; return [] },
    remove_version: ({ modId, version }) => { state.versionLists[modId] = versions(modId).filter((item) => item.version !== version) },
    get_dependency_issues: () => state.issues,
    get_dependencies: ({ modId }) => state.dependencies[modId] ?? [],
    set_dependencies: ({ modId, dependencies }) => { state.dependencies[modId] = dependencies; state.issues[modId] = (state.issues[modId] ?? []).filter((warning) => dependencies.some((dependency) => dependency.id === warning.id)) },
    get_ownership_conflicts: () => state.ownership,
    verify_deployments: () => state.verification,
    folder_updates: () => state.folders,
    get_cached_updates: () => state.updates,
    get_update_checks: () => state.checks,
    check_mod_updates: ({ modId }) => { state.checks[modId] = { checkedAt: new Date().toISOString(), error: null }; return state.updates[modId] ?? { repository: "", release: null, comparison: "none" } },
    list_mod_releases: ({ modId }) => [state.updates[modId]?.release ?? release],
    check_repository: () => state.repositoryRelease,
    staging_issues: ({ modId }) => state.staging[modId] ?? [],
    reset_staging: ({ modId }) => { const count = state.staging[modId].length; state.staging[modId] = []; return count },
    plan_deployment: ({ modId, version }) => ({ modId, version, files: [file(`plugins/${modId}.asi`)], warnings: [], ...state.plans[modId] }),
    apply_deployment: ({ request }) => { find(request.modId).status = "enabled"; state.verification[request.modId] = []; return { hardLinks: 1, copies: 0, symlinks: 0, removed: 0 } },
    disable_mod: ({ modId }) => { find(modId).status = "disabled" },
    remove_mod: ({ modId }) => { state.mods = state.mods.filter((item) => item.id !== modId) },
    mod_edit_data: ({ modId }) => ({ versions: versions(modId), dependencies: state.editDependencies[modId] ?? Object.fromEntries(versions(modId).map((item) => [item.version, []])), exclusions: state.editExclusions[modId] ?? [], strategy: null, destinations: state.editDestinations[modId] ?? { "1.0.0": [{ path: `${modId}.asi`, destination: `plugins/${modId}.asi` }] }, folderPath: find(modId).source === "folder" ? "D:\\mods\\folder" : null }),
    mod_settings: ({ modId }) => state.modSettings[modId] ?? [],
    preferred_mod_setting: ({ modId }) => state.preferredSettings[modId] ?? null,
    set_preferred_mod_setting: ({ modId, path }) => { if (path) state.preferredSettings[modId] = path; else delete state.preferredSettings[modId] },
    auto_merge_mod_settings: ({ modId }) => Boolean(state.autoMergeSettings[modId]),
    set_auto_merge_mod_settings: ({ modId, enabled }) => { state.autoMergeSettings[modId] = enabled },
    save_mod_setting: ({ save }) => { const item = state.modSettings[save.modId].find((item) => item.path === save.path); return Object.assign(item, { content: save.content, hash: save.content, exists: true }) },
    reset_mod_setting: ({ reset }) => { const item = state.modSettings[reset.modId].find((item) => item.path === reset.path); if (!reset.confirm) throw { code: "mock", message: "confirmation required" }; return Object.assign(item, { content: item.defaultContent, hash: item.defaultContent, exists: true }) },
    merge_mod_setting: ({ merge }) => { const item = state.modSettings[merge.modId].find((item) => item.path === merge.path); if (!merge.confirm) throw { code: "mock", message: "confirmation required" }; return Object.assign(item, { content: `${item.content}\n; new option\ncount=2`, hash: "merged", exists: true, mergeAvailable: false }) },
    preview_mod_setting_merge: () => ({ lines: [], additions: 0, removals: 0, newSettings: [{ section: null, key: "count", value: "2" }] }),
    mod_setting_backups: ({ modId }) => state.configBackups[modId] ?? [],
    preview_mod_setting_backup: () => ({ lines: [{ kind: "removed", text: "enabled=false", oldLine: 1, newLine: null }, { kind: "added", text: "enabled=true", oldLine: null, newLine: 1 }], additions: 1, removals: 1 }),
    restore_mod_setting_backup: ({ request }) => { const item = state.modSettings[request.modId].find((item) => item.path === request.path); if (!request.confirm) throw { code: "mock", message: "confirmation required" }; return Object.assign(item, { content: "enabled=true", hash: "restored", exists: true }) },
    save_mod_edit: ({ edit }) => { Object.assign(find(edit.modId), { id: edit.id, name: edit.name, repository: edit.repository, sourceUrl: edit.sourceUrl }) },
    inspect_import: ({ path, source }) => ({ token: "token", source, originalName: path.split("\\").pop(), sourcePath: path, id: state.inspectionIdentity?.id ?? "new-mod", name: state.inspectionIdentity?.name ?? "New Mod", version: state.inspectionVersion, loader: false, dependencies: [], metadata: state.inspectionMetadata, metadataWarnings: state.inspectionMetadataWarnings, compatOptions:state.inspectionCompatOptions, files: state.inspectionFiles ?? [
      { path: "plugins/new.asi", destination: "plugins/new.asi", suggestedDestination: null, size: 10, sha256: "a", metadata: false, optional: false, autoExcluded: false, exclusionReason: null },
      { path: "docs/readme.txt", destination: null, suggestedDestination: null, size: 5, sha256: "b", metadata: false, optional: true, autoExcluded: true, automatic: true, exclusionReason: "documentation" },
    ] }),
    inspect_loader: ({ path }) => ({ token: "loader-token", source: "archive", originalName: path.split("\\").pop(), sourcePath: path, id: "vise", name: "VISE", version: state.loaderVersion, loader: true, dependencies: [], metadata: null, files: [{ path: "xinput1_4.dll", destination: "xinput1_4.dll", suggestedDestination: null, size: 10, sha256: "a", metadata: false, optional: false, autoExcluded: false, exclusionReason: null }] }),
    get_import_decisions: () => ({}),
    download_git: ({ filename }) => `D:\\stage\\.modmanager\\downloads\\id\\${filename}`,
    discard_import: () => null,
    set_repository: ({ repository }) => repository,
    save_game_launch: ({ settings }) => ({ ...commands.get_game_launch(), ...settings }),
    stage_import: ({ request }) => { const existing = find(request.id); const next = mod(request.id, request.name, existing?.status === "disabled" ? "disabled" : "staged", { version: request.version, loader: request.id === "vise" || Boolean(existing?.loader), source: existing?.source ?? "archive", repository: existing?.repository ?? null, sourceUrl: request.sourceUrl ?? existing?.sourceUrl ?? null }); if (existing) Object.assign(existing, next); else state.mods.push(next); delete state.updates[request.id]; return next },
    "plugin:dialog|message": ({ buttons }) => (state.confirm ? buttons?.OkCancelCustom?.[0] ?? "Yes" : "Cancel"),
    "plugin:dialog|open": () => state.picked,
    "plugin:opener|open_url": () => null,
    "plugin:clipboard-manager|write_text": ({ text }) => { state.clipboard = text },
    "plugin:event|listen": ({ event, handler }) => { state.listeners[event] = handler; return handler },
    "plugin:event|unlisten": ({ event, eventId }) => { if (state.listeners[event] === eventId) delete state.listeners[event] },
  }

  localStorage.setItem("modmanager.setup-complete", "1")
  localStorage.removeItem("modmanager.library-sort")
  localStorage.removeItem("modmanager.activity-errors-seen")
  localStorage.removeItem("modmanager.vise-asset")
  sessionStorage.clear()
  window.__MOCK__ = state
  state.emit = (event, payload) => callbacks.get(state.listeners[event])?.({ event, payload })
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} }
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
    transformCallback: (callback) => { const id = ++callbackId; callbacks.set(id, callback); return id },
    invoke: async (name, args = {}) => {
      state.calls.push({ name, args: clone(args) })
      if (state.delays[name]) await wait(state.delays[name])
      const failure = state.failures[name]
      const message = typeof failure === "object" ? failure[name === "remove_version" ? args.version : args.modId ?? args.request?.modId ?? args.request?.id] : failure
      if (message) { if (name === "check_mod_updates") state.checks[args.modId] = { checkedAt: new Date().toISOString(), error: message }; throw { code: "mock", message } }
      if (!commands[name]) throw { code: "mock", message: `Unmocked command: ${name}` }
      return clone(commands[name](args) ?? null)
    },
  }
  const seenConfirmations = new WeakSet()
  new MutationObserver(() => {
    const dialog = document.querySelector("[data-confirmation-dialog]")
    if (!dialog || seenConfirmations.has(dialog)) return
    seenConfirmations.add(dialog)
    const args = { message: dialog.dataset.message, title: dialog.dataset.title, okLabel: dialog.dataset.ok, cancelLabel: dialog.dataset.cancel }
    state.calls.push({ name: "confirm_action", args: clone(args) })
    state.calls.push({ name: "plugin:dialog|message", args: { message: args.message, title: args.title, kind: "info", buttons: { OkCancelCustom: [args.okLabel, args.cancelLabel] } } })
    if (typeof state.confirm !== "boolean") return
    dialog.querySelector(state.confirm ? "[data-confirmation-accept]" : "[data-confirmation-cancel]")?.click()
  }).observe(document, { childList: true, subtree: true })
})()
