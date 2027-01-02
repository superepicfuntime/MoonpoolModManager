# Changelog

[Latest published release](https://github.com/superepicfuntime/MoonpoolModManager/releases/latest) ·
[First release](#100) ·
[All releases](https://github.com/superepicfuntime/MoonpoolModManager/releases)

Entries are grouped by version; historical versions without a standalone release
are marked below.

## 1.7.13

- Add **Hide Installed** to Discovery, including staged, deployed, and disabled
  mods, without losing pagination when a page contains only installed results.
- Pair Discovery results for the default two-column layout without duplicates,
  center the loading indicator, and increase thumbnail previews.
- Refresh curated Git listings with SuperEpicFuntime's Windows/VISE mods,
  including Universal Settings, Panda Mart, No Witnesses, Lively NPCs,
  Better Partner, and Steam Controller Plus. Exclude Linux/PengVIn-only
  originals when a Windows fork is available; Steam Controller Plus is marked
  as in development.

## 1.7.12

- Add an offline Changelog popup beside the sidebar version.
- Detect configuration created after deployment by matching deployed filenames
  (`Example.asi` matches `Example.ini` and `Example-settings.ini`) or a mod-specific
  folder; avoid shared-folder guesses and files claimed by another mod.
- Show recently changed mods in the Dashboard Library Snapshot and identify mods
  by name in Activity, including staged, deployed, and disabled actions.
- Keep Launch Game locked immediately and wait 10 seconds after a successful
  launch request before checking whether the game opened. Failed launches unlock
  immediately.
- Keep bulk update failures visible in Library without adding them to Activity
  Errors. Updating a disabled mod keeps it disabled. Use silent, Moonpool-styled
  confirmation dialogs with custom buttons.
- Improve narrow layouts, keep dialog headers and close controls visible while
  scrolling, inset scrollbars from rounded edges, and use a third Discovery
  column on wide windows.
- Speed up filesystem and diagnostics work: reuse website data, Discovery
  enrichment, ownership and process observations, config parsing and archive
  scans, and add scoped history indexes. Restore all missing staging records in
  one sync while retaining immutable versions and conflict checks.

## 1.7.11

- Speed up Discovery by checking sources concurrently and show a loading
  indicator while clearing old results between pages and searches.
- Show only confirmed compatibility with the configured runner, as a shield
  icon with an explanation; omit VISE and bundled ViceHook requirements from
  Discovery and let enabled VISE satisfy ViceHook dependencies.
- Use the shared optional-dependency checkbox and preserve existing complex
  version ranges when toggling it.
- Add an importable agent guide for MCP and desktop/UI validation, including
  safe backup and approval workflows.

## 1.7.10

- Increase the default window size and keep selected Library actions visible
  without horizontal scrolling, including at the previous default width.
- Add single-error clearing in Activity, optional dependencies, VISE ABI
  requirement inference, and curated requirement details.
- Add declarative compatibility files with optional asset choices, including
  Epilogue VI's optional Extended Home Life plugin; support bundled and AppData
  rules without running third-party scripts.
- Quiet known source-check failures and automatically link known Git URLs
  entered as manual sources.

## 1.7.9

- Fix clear buttons in searches and filters so edge clicks work and focus returns
  to the field. Keep disabled mods in update checks and show their available updates
  without enabling them automatically.
- Recover existing staging folders automatically and keep per-version records for
  mod sources, dependencies, exclusions, and file decisions.
- Prevent interrupted disables from getting stuck: skip files already missing,
  recover matching backup copies, and check backups before changing game files.
  Allow ID changes for hard-linked mods without moving open staging folders.
- Filter Linux-only assets and releases, and show runner compatibility when a
  source lists it. Unknown compatibility never blocks an import.
- Accept inconsistent mod metadata without blocking import, including native or
  mixed `mods.json` packages; warn about invalid or ambiguous fields and preserve
  safe inferred values.
- Infer companion destinations from a root script or plugin, and suggest `mods/`
  for generic `.dll` files while keeping `.asi` suggestions under `plugins/`.

## 1.7.8

- Automatically map `addon-packs/` and `mods/addon-packs/` to
  `mods/addon-packs/` during import review, including wrapped archives.
- Add GTA6-Mods.io to Discovery and supported mod-page imports; prefer linked
  Git releases and support hosted downloads. Surface GTA6 Mods FR errors when
  it is explicitly selected without hiding other sources in general searches.
- Expand curated Git Discovery and automatically hide repositories that return
  not found or gone; temporary network or rate-limit failures do not hide them.
- Make manual import a compact asset-style option and keep Download & Review
  as the rightmost primary action.

## 1.7.7

- Highlight only new configuration settings and their values in merge previews; omit copied
  values and layout changes from the preview.
- Let users explicitly replace saved values with the new defaults from the merge dialog,
  with confirmation and a backup. Keep existing values by default.

## 1.7.6

- Integrate manually downloaded checked mods into existing Library entries and preserve their
  dependencies and file decisions. Add an import option to Add Mod and Library release review;
  case-insensitive IDs and unique display names prevent duplicate entries.
- Infer hyphenated archive versions without losing mod names: `Adrenaline-Plus-0-1-2.zip`,
  `Trunk-Plus-0-1-1.zip`, and `Zombix-Plus-0-1-2.zip` now parse as `0.1.2`, `0.1.1`,
  and `0.1.2`, respectively.
- Carry existing configuration values into the new default template instead of mixing old
  and new layouts and comments. Settings absent from the new INI template are preserved
  separately; JSON retains the new template's key order.

## 1.7.5

- Exclude VISE-generated `scripts/.data/` files from mod configuration discovery and manual
  configuration overrides, including `bin/scripts/.data/` layouts. Matching mod IDs no longer
  cause runtime data to appear in Mod settings.

## 1.7.4

- Return to Library after successful imports and profile rollbacks while preserving success feedback.
- Choose a primary configuration file to open in Mod settings.
- Add opt-in automatic merging of new configuration defaults and comments per mod; preserve
  existing values and keep a backup. Library flags available defaults. INI/CFG text and JSON
  are supported; TOML, YAML, and XML remain editable but require manual merging.

## 1.7.3

- Support `mods.json` for script-only imports with validation and explicit fallback; keep it separate from general and VISE package metadata.
- Load default Discovery results on the first visit each session and remove the
  Browse mods button; searching with an empty query still reloads defaults.
- Block game launch during critical mod operations, including rollback, staging
  updates, profile switching, and configuration changes, across Moonpool windows.
- Fix mod ID edits failing with a foreign-key error when profile selections or
  ownership priorities reference the mod.

## 1.7.2

- Preview configuration merges and restore earlier per-file configuration backups with
  explicit confirmation.
- Add per-mod and profile rollback to previous successfully deployed versions, and warn about
  deployed dependency or ownership issues before launch.
- Add shareable mod lists with IDs, versions, and public sources; importing compares entries
  without downloading or deploying files.
- Add a clear button to Discovery search that resets to default results.
- Add clear controls to Library and Activity filters and suppress stale folder-change badges
  after a version update.
- Separate detailed user and architecture guides; keep internal release-status
  markers out of generated release notes.

Includes the unpublished 1.7.1 changes: additive INI/CFG defaults merging,
Fair Races source matching, and folder version suffixes.

## 1.7.1

<!-- Release status: Unreleased; included in 1.7.2. -->

- Add an explicit configuration merge that preserves user values while adding missing INI/CFG
  settings and comments from verified defaults.
- Avoid confusing Fair Races with its FairRacesAuto extension when linking sources or
  matching installed mods; filter GTA6 Mods FR navigation and legal pages from discovery.
- Auto-increment folder mod versions with a suffix iterator without changing the base
  semantic version.

## 1.7.0

- Add a per-mod text editor with syntax highlighting, automatic configuration detection, and
  verified default restoration with backups and conflict protection. Keep Mod settings visible
  but disabled when no configuration is detected.
- Expand safe update staging and automatic deployment to folder changes and native `.asi`/`.dll` release assets alongside archives; remember explicitly chosen assets across versions
  and skip redundant release review.
- Lock game launch throughout automatic update deployment and clarify when updates are
  deploying or remain staged.
- Defer Discovery requests until you search, browse, or select a source.

## 1.6.0

- Add experimental Discovery with VISE, GTA6Mods, GTA6 Mods FR, and curated public Git
  repositories; group matching listings and show available sources.
- Add discovery search, source/category filters, sorting, pagination, thumbnails, and
  staged/deployed indicators without implying endorsement or false update availability.
- Open the intended Settings section directly, start old-version cleanup from Dashboard, and
  prevent duplicate manual deployments while a mod is already deploying.

## 1.5.2

- Skip update review when only existing files change and earlier destinations can be reused;
  still review new runtime files and changed metadata.
- Automatically deploy updates to previously deployed mods when safe; conflicts stay staged
  for manual resolution, and notifications distinguish staged and deployed updates.
- Add old-version cleanup in Settings, a Dashboard warning when removable versions take
  significant space, and opt-in automatic cleanup. Keep the latest version and versions
  selected or enabled in any profile.

## 1.5.1

- Identify profiles by their runner executable as well as their game folder; profiles for the
  same runner switch safely even when their folders differ.
- Show and configure each profile's runner in Settings, and preserve runner arguments when
  creating another profile for the same runner.

## 1.5.0

<!-- Release status: Unreleased; no standalone release. -->

- Add deployment profiles for separate game folders or multiple mod selections for the same
  runner; switching confirms before disabling old mods and deploying saved selections.
- Share staged versions across profiles and keep launcher settings separate for different
  game folders.

## 1.4.4

- Back up and restore mod sources, deployment status, per-file destinations and exclusions,
  configuration overrides, and conflict choices without deploying or moving game files.
- Report missing mods, versions, and staged files, and list manual deployment actions needed
  to match an imported configuration.

## 1.4.3

<!-- Release status: Unreleased; no standalone release. -->

- Block game launch while mods are actively being deployed, including from another Moonpool window.
- Detect the corresponding runner rather than the launcher so an open Tequila, Vodka, or LARP
  launcher does not mark the game as running.

## 1.4.2

<!-- Release status: Draft release; not published. -->

- Prefer public Git repositories linked by VISE mod pages or descriptions, falling back to
  website releases when Git has no usable releases.
- Add GTA6Mods.site as a mod source, including public downloads and linked Git repositories;
  follow redirects between supported websites when looking for a public Git repository.
- Follow mod-page source links between supported websites, including VISE links to
  GTA6Mods.site, to find the original Git repository.
- Use linked Git releases for initial imports and updates, and save the discovered Git
  repository as the mod's source when it is available.
- Add Back and Forward navigation for visited views, including mouse-button shortcuts.
- Map ASI plugins and their assets from `mods/` to `plugins/`; preserve the original layout
  when a package also contains DLLs.
- Show each staged version's payload size and the total size available for old-version cleanup.

## 1.4.1

- Warn before launching when mods are staged but not deployed; cancel or launch anyway.
- Fix false VISE updates for GTA6 Mods FR pages and prevent cached VISE releases from
  appearing for unrelated manual sources.
- Allow LibertyCity imports without published versions; infer versions from filenames when
  possible and keep unsupported update checks in the Library without repeated errors.
- Run Dashboard checks concurrently, include supported manual sources, and skip redundant
  asset selection for single-asset websites.
- Avoid duplicate-ID warnings for folder updates and automatically add VISE as a dependency
  for VISE package mods.
- Add a non-blocking disclaimer about verifying third-party mod authenticity and safety
  independently.

## 1.4.0

<!-- Release status: Draft release; not published. -->

- Automatically exclude installation scripts and common documentation files; hide built-in
  exclusions by default while keeping explicit overrides visible.
- Preserve image, model, sound, and other asset files, including those inside documentation
  or example folders.
- Save optional manual source URLs during archive and standalone imports; check VISE,
  GTA6Modding (checks only), GTA6 Mods FR, and LibertyCity, preferring linked Git repositories
  when available.
- Check all eligible mod sources and folders from Library; minor validation errors still
  notify and remain in Activity without flagging its sidebar badge.
- Show actionable source URLs and mod names when website update checks fail; allow
  LibertyCity versions in filenames when the page omits a version.
- Choose which mod owns each conflicting file and restore the previous owner when safe; warn
  immediately when Add Mod or Edit Mod uses an existing ID.
- Keep resolved conflicts editable in Library diagnostics without showing unresolved warning badges.
- Combine identical Activity errors across restarts and time gaps, retaining their occurrence
  count and first/last seen times.
- Group conflicting files by mod and select a winner for all files in a group, with
  individual overrides still available.

Includes the unpublished 1.3.1 changes.

## 1.3.0

- Publish the portable app as `Moonpool.exe` without a version suffix; the updater still
  recognizes legacy release assets.
- Keep the previous executable until the replacement launches successfully, and retry backup
  cleanup on the next launch if needed.
- Show the latest update check inside Dashboard Updates, and automatically increment
  duplicate folder versions without reusing staged patches.
- Parse `min_vise_version` and `max_vise_version` as VISE dependencies.
- Stage explicitly requested VISE updates without review when the Windows asset is known;
  remember manual asset overrides and leave deployment separate.

Includes the unpublished 1.2.1 changes. Versions through 1.2.0 need one manual download to
adopt the stable `Moonpool.exe` filename.

## 1.2.0

- Re-read mod metadata during updates and flag changed dependencies, exclusions,
  destinations, and configuration files for review; preserve earlier choices when metadata is
  absent. Dependency ranges now have separate minimum and maximum fields.
- Manual mod update checks also check for new Moonpool releases. Remove old staged versions
  together with one confirmation; the selected and any enabled versions are kept.
- Organize Edit Mod and Settings into labeled sections, add a separate Launch section, and
  place Run Setup Wizard beside Save Folders. Hide the identity callout when Git release
  assets are shown.
- Add persistent, expandable errors in Activity with possible fixes and a sidebar badge for
  new errors. Failed Settings and Edit Mod saves offer Revert to restore the last saved
  values.
- Show compact feedback above Launch Game: up to two notifications, with full error details
  available. Success messages clear automatically; errors remain until dismissed or a retry
  succeeds.

Includes the unpublished 1.1.3 changes.

## 1.1.2

Includes the changes prepared for 1.1.1, which was not published.

### Added

- Proactive Library diagnostics for overlapping destinations and compatible dependency
  versions, including explicit dependency-ID replacement.
- Copy error details from alerts and open the application logs folder from Settings.
- Show when repository updates were last checked and identify each failed repository.
- Drag an archive, folder, `.asi`, or `.dll` onto Add Mod or the Library to open the normal
  import review.
- Detect configuration filenames such as `rv_config.txt` and let users mark or unmark files
  in import review and mod editing; manual choices carry into updates.

## 1.1.0

### Added

- In-app Moonpool updates: check at startup or in Settings, verify the portable EXE against
  the published SHA-256, and restart to install it. Users of 1.0.1 must download this version
  manually once to get the updater.
- Library selection with checkboxes, row clicks, and Shift-click ranges; bulk actions apply
  only to selected mods. Filters cover updates, status, and issues.
- Actions to open a staged version's payload or a folder mod's source folder.
- Tequila launcher detection.

### Changed

- Safe deployments apply directly; reviews remain for conflicts. The message after adding a
  mod also offers **Deploy**.
- Deployment status is the primary badge; other notices are compact icons. Filters sit beside
  sorting, and the default sort puts mods with notices first except disabled mods.
- **Enable** skips review unless a file conflicts. **Enable All** appears when nothing is
  enabled, and staged-but-undeployed mods can now be disabled.
- GitHub links are cleaned to the repository, including release pages and tracking queries.
  The `-VISE` packaging suffix is ignored when comparing versions; genuine prereleases such as
  `-rc2` are preserved.

### Fixed

- Configuration files are separate writable copies: they are deployed only when missing, and
  never overwritten, checked, or removed. Existing linked configurations are converted the
  next time a mod is deployed, enabled, or a deployed mod is disabled.
- **Update All** stages every selected update instead of only the first.
- Launcher paths accept quotes and trailing arguments; Settings clears old errors after a
  successful save.
- Files, dependencies, and updates are rechecked after every action, including failed ones.

## 1.0.1

Dependency maintenance release; no user-facing behavior changes.

- Update TypeScript to 7.1.2, `@types/node` to 26.6.12, and `lucide-react` to 1.96.0.
- Update `sevenz-rust2` to 0.30.0, `sysinfo` to 0.38.4, `rusqlite` to 0.44.0, and `sha2` to 0.11.3.

## 1.0.0

First public release.

- **Import** mods from GitHub, GitLab, Gitea, Forgejo, and Codeberg releases, archives
  (`.zip`, `.vmod`, `.7z`, `.rar` ), local folders, and standalone `.asi` or `.dll` files.
  You review every import before it is staged.
- **Deploy safely** with hard links, copies, or optional symbolic links. Moonpool asks before
  replacing files it does not own or that you edited, backs up originals, and rolls back if
  something fails.
- **Switch versions** at any time. Staged versions never change, so you can always go back.
- **Stay up to date** with release checks for linked repositories and change detection for
  local folders.
- **Handle dependencies** with warnings for missing or incompatible mods and a Deploy All
  that installs them in order.
- **Verify files** against recorded hashes, and restore changed staged files from a matching copy.
- **Install VISE**, the native mod loader, and launch the game from the app.
- **Back up** the catalog or share your mod configuration. Settings from earlier test builds
  are moved automatically.
