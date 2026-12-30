# Moonpool Mod Manager

Moonpool is a Windows desktop manager for staging, deploying, and rolling back
GTA VI mods. It uses Tauri 2 and Rust for filesystem operations and React for
the interface.

It never replaces an unowned file or a managed file you edited without asking.
Originals are backed up and restored when you disable a mod unless you choose
to keep your edits. Mod configuration files are handled separately and are never
overwritten during deployment.

[Download](#download) · [Getting started](#getting-started) ·
[Mod metadata](#mod-metadata) · [Settings](#settings) ·
[Data and logs](#data-and-logs)

## Download

Download the portable app from
[Releases](https://github.com/superepicfuntime/MoonpoolModManager/releases) and
run it. There is nothing to install. It is not code-signed, so Windows SmartScreen
may warn you when you open it.

Moonpool needs 64-bit Windows 10 or 11 and the
[WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/),
which Windows 11 includes.

- **Update:** Moonpool checks for new releases at startup. Use **Settings** to
  check manually, download and verify an update, then restart to install it.
  Your settings and mods stay in place. You can also replace the EXE manually.
  Versions before 1.1.0 need one manual update to get the in-app updater.
- The portable download is named **`Moonpool.exe`**. Updates replace the running
  file under its existing name; the previous executable is kept only until the
  replacement launches successfully. Versions through 1.2.0 look for the old
  versioned asset name, so download `Moonpool.exe` manually once when upgrading
  from those versions to adopt the stable filename.
- **Remove:** use **Disable All** in the Library to remove deployed mods and
  restore your original files; it also disables staged mods. Then delete the
  app and its [data folders](#data-and-logs) if you no longer need them.

## Run from source

Install Node.js 24 or later, Rust, and the
[Tauri prerequisites](https://tauri.app/start/prerequisites/), then run:

```sh
npm ci
npm run tauri dev
```

See [DEVELOPMENT.md](DEVELOPMENT.md) for tests and architecture.

## Getting started

Use **Go back** and **Go forward** in the top bar to move through recently
visited views. Mouse back/forward buttons and browser back/forward shortcuts
also work. Navigating to a new view clears forward history.

1. Choose a **staging folder** (mod versions and backups) and a **game folder**
   in the setup wizard. Neither may contain the other.
2. Use **Add Mod** to import a mod, then review its ID, name, version, and
   destinations. Staging does not change the game folder.
3. Use **Deploy** in the Library. It applies immediately unless a conflict
   needs your decision.

Use **Mod settings** in the Library to edit detected configuration files for
the current version. The editor shows the deployed text or, before deployment,
the staged default when available. Deploy the mod first to save changes. A
default can be restored from a verified archive or staged copy; Moonpool asks
before replacing an existing game file and keeps a backup in staging. Common
configuration files are detected automatically; Edit can mark other files as
configuration. Newly generated game configuration is recognized when its name
or containing folder matches the mod ID. UTF-8 text up to 1 MB is supported.
Syntax colors cover INI/CFG, JSON, TOML, YAML, and XML; unknown text stays plain.
Configuration editing is text-only, with syntax highlighting where supported.
The Library keeps **Mod settings** visible but disabled when no configuration
is detected.
For INI/CFG text files, **Merge new defaults** adds missing settings and comments
from a verified default without replacing existing values or comments. It asks
before writing and keeps a backup; save or discard unsaved edits first.

## Adding mods

The experimental **Discovery** page searches VISE, GTA6Mods, and GTA6 Mods FR and can
prefill a result in Add Mod. Results are not vetted; verify the publisher and
mod independently before installing. Filter by source or unified category and
sort by popularity, date, or installed update status when available.
Known public Git repositories are included as an additional source; matching
website and Git listings are grouped, and installed mods are identified.
Discovery requests sources only after you search, browse, or select a source.
It is paginated; use the page controls to load more results. Curated
Git results use repository previews and are not endorsements or affiliations.
Site navigation and legal pages are excluded from GTA6 Mods FR results.
GTA6 Mods FR thumbnails and descriptions are shown when its public pages are
accessible; if it blocks requests, results from the other sources remain usable.

Moonpool does not endorse or guarantee the authenticity or safety of any
third-party mod or source. You are responsible for verifying both independently
before downloading or installing a mod. Check the publisher, official project
or source, and file details; use a trusted malware scanner where appropriate.
Supporting a website or checking a release does not mean Moonpool has vetted it.

| Source | Details |
| --- | --- |
| Git release | GitHub, GitLab, Gitea, Forgejo, and Codeberg, including self-hosted servers |
| Mod website | VISE, GTA6Modding (update checks only), GTA6 Mods FR, LibertyCity, and GTA6Mods.site |
| Archive | `.zip`, `.vmod`, `.7z`, and `.rar` |
| Local folder | Watched for changes after import |
| Standalone file | `.asi` or `.dll` |

- Imports are limited to 2 GB uncompressed and 10,000 entries. Links, path
  traversal, encrypted archives, and multipart RAR files are rejected.
- Known folders such as `plugins/` and `scripts/` are mapped automatically.
  ASI plugins packaged under `mods/` and their accompanying assets default to
  `plugins/` instead; packages that also contain DLLs keep their original layout.
  Documentation and other non-runtime files are excluded unless you choose a
  destination for them. Installation scripts (`.cmd`, `.bat`, `.ps1`, and
  recognized setup scripts) and documentation such as README, LICENSE,
  THIRD-PARTY and CHANGELOG files are hidden by default; use **Show
  automatically excluded files** to inspect or explicitly include them.
  Image, model, sound, and other asset files are kept even in documentation
  folders unless an explicit exclusion applies.
- Staged versions are read-only and never change. Updates reuse your earlier
  destinations and exclusions. If a staged file is changed outside Moonpool,
  **Review / reset staging** can restore it only from a matching known-good copy.
- Add Mod and Edit Mod warn immediately when another mod already uses the
  entered ID, ignoring case. A case-only change to the mod you are editing is
  allowed.
- Git repository links can include a releases page or tracking query; Moonpool
  cleans them to the repository. A linked semantic release tag takes precedence
  over packaging suffixes such as `-VISE`; prereleases such as `-rc2` are kept.
- Archive and standalone imports can save an optional manual source URL for
  later reference. For supported mod websites, Moonpool checks the latest version
  and prefers a linked Git repository when available. Public downloads are
  supported; if a site requires a browser challenge or sign-in, download there
  and import the archive yourself. If a page does not publish a mod version,
  check it manually or link a Git repository. LibertyCity imports still work:
  Moonpool infers a version from the filename when possible, otherwise you can
  enter it in import review. Unsupported version checks remain marked in the
  Library without generating repeated errors. GTA6Modding is update-check only.
  VISE mod descriptions are also searched for a public source repository when
  no source URL is provided. If that Git repository has no usable releases,
  Moonpool falls back to the website.
  Redirects between supported websites are followed when checking sources and
  looking for a public Git repository. A mod page that links to another
  supported website is also followed to find the original repository.
  LibertyCity filenames are checked for version information when no version is
  published on the page.
- **Check All** in Library checks all eligible mod sources and folders, plus
  Moonpool updates. When mods are selected, it checks the selection. The
  Dashboard's **Check** also checks supported manual mod websites and VISE;
  checks run concurrently.
- Repository downloads are deleted once staged, because the version keeps its
  own copy of the archive. Abandoned downloads and import reviews are removed at
  startup after seven days.
- Drag one archive, folder, `.asi`, or `.dll` onto **Add Mod** or the
  **Library** to open the normal import review. The picker remains available.

### Mod metadata

Use `vmod.json` at the archive root for a standard mod. `mod.json` and
`mods.json` are also recognized; keep only one metadata file at the same
directory level.

```json
{
  "id": "example-mod",
  "name": "Example Mod",
  "version": "1.0.0",
  "dependencies": { "example-base": ">=1.0.0" }
}
```

`id`, `name`, and `version` are optional if you confirm them during import.
Dependencies are optional; ranges use SemVer. You can also supply an array of
dependency IDs or objects such as `{"id":"example-base","range":">=1.0.0"}`.
For VISE packages, use `vise.mod.json` instead: Moonpool maps its files to
`packages/<id>/` and automatically marks VISE as a dependency when no explicit
VISE dependency is present.

## Deploying

- Moonpool hard links files when both folders share a volume and copies them
  otherwise. You can require hard links, copies, or symbolic links globally or
  per mod. Symbolic links may need Windows Developer Mode.
- Unowned files, edited files, and files owned by another mod must be resolved
  before a plan can be applied. For overlapping mods, choose which mod should
  own each file. If the overriding mod is disabled or removed, the previous
  enabled owner is restored when no other mod claims that file. Resolved
  overlaps no longer show ownership or deployment-difference warnings; open
  **Conflicts & Dependencies** and expand **Resolved conflicts** to change one.
  Conflicts are grouped by mod. In deployment review, choose a winner for all
  files in a group, then override individual files if needed.
- Configuration files are only deployed when they do not exist yet. After that
  they are yours: Moonpool never overwrites, checks, or removes them.
  Older linked configurations are converted to independent copies the next time
  a mod is deployed, enabled, or a deployed mod is disabled.
- Moonpool detects common configuration extensions and names such as
  `rv_config.txt`. Use **Config** in import review or mod editing to mark any
  other file, or to opt out of automatic detection. Manual choices are reused
  for updates; manifests cannot be marked as configuration. Configuration
  choices are available in 1.1.2.
- If an operation fails or the app closes partway through, its changes are
  rolled back.
- **Deploy All** deploys dependencies first and retries only what failed.
  Missing or incompatible dependencies warn but do not block. The bulk dialog
  lets you choose staged mods and resolve conflicts individually.
- **Versions** deploys or removes a staged version. **Disable** removes a
  mod's files but keeps its staged versions; it can also disable a staged mod
  that has never been deployed. **Enable** puts them back, and asks only if a
  file conflicts.
- **Remove old versions** removes all staged versions except the one selected
  in the Versions dialog and any enabled version. It asks once for the whole
  cleanup and reports any versions it could not remove. A mod always keeps at
  least one version. The Versions dialog shows each staged payload's size and
  the total size of versions available for removal.
- Click a mod row or its checkbox to select it, then deploy, enable, disable,
  update, or remove only those mods. Shift-click a row or checkbox to select
  the range from your last selection in the current sort order. The header
  checkbox selects visible results; a search does not clear earlier selections.
  **Clear selection** returns to actions for all mods.
- Filter the Library by **Updates**, **Staged**, **Enabled**, **Disabled**, or
  **Issues**. Filters work with search and preserve selections. **Open staged
  folder** opens the selected version's payload directory; folder mods also
  offer **Open source folder**.
- Deployment status is the primary badge. Updates and other notices appear as
  compact icons; hover over or keyboard-focus an icon to see its label and details. The
  default sort puts mods with notices first, except disabled mods.
- Use **Review conflicts and dependencies** next to the Library mod count to see
  overlapping destinations and compatible staged versions for dependency issues.
  You can edit a conflicting destination, review an owned file, or choose a
  suggested dependency ID. Nothing is changed until you choose an action.

## Keeping mods healthy

- Deployed files are checked against their recorded hashes when the Library
  opens or regains focus, and with **Verify Files**.
- **Review deployed changes** can restore changed staged files, but only from
  a copy whose hash matches. It never overwrites game files.
- Linked repositories are checked at startup and on request. Folder mods are
  compared with their source folder. The Dashboard shows when updates were last
  checked and a summary if any checks failed; Activity keeps the individual
  errors. The Library also marks failed checks on the mod row. Manual mod
  update checks also check for a new Moonpool release.
- Folder updates append the next unused iterator when the manifest repeats
  the staged version (`1.0.0-1`, `1.0.0-2`), without incrementing the base
  version. A different explicit manifest version is preserved. Known
  folder changes can be staged and deployed without opening manual review;
  new files or removed runtime files still need a decision.
- **Update All** stages the updates you select, reusing each mod's destinations
  and exclusions, including folder changes and native Git release assets
  (`.asi` and `.dll`) alongside archives. Updates that need a decision, including changed manifest
  dependencies or exclusions, are left for you to review. When metadata is
  absent, earlier dependency and exclusion choices are retained.
- Individual updates with only existing files also stage directly when earlier
  choices are available; new runtime files or changed metadata still open review.
- A single supported release asset is used directly. If a release has several
  assets, an explicit choice is remembered across versions; use **Edit** →
  **Review releases** to choose another asset.
- Updates to already deployed mods are applied automatically when safe. New
  files or changed metadata may still need review; conflicts remain staged for
  manual resolution. Mods that were not deployed stay staged.

Dependencies can be entered with separate minimum and maximum versions.
`min_vise_version` and `max_vise_version` in mod metadata become inclusive
minimum and maximum dependencies for `vise`.

## Settings

- **Old staged versions** shows removable payload space across all mods and
  offers a single cleanup confirmation. The latest version and any version
  selected or enabled in a profile are kept. Dashboard warns when removable
  versions use at least 1 GB, or at least 100 MB and 50% of staged space.
  Automatic cleanup at the same threshold is optional and off by default.
- **Run Setup Wizard** is beside **Save Folders** if you want to review your
  folder setup again.
- Failed Settings and Edit Mod saves offer **Revert** to restore the last
  saved values without undoing successful operations.
- **Launch Game** detects LARP, Vodka, and Tequila launchers near the game
  folder, or uses an executable or Steam URL that you choose. An open launcher
  does not mark the game as running; Moonpool checks its corresponding runner.
  Launch is blocked while mods are actively deploying. It warns before launching
  when mods are staged but not deployed; you can cancel or launch anyway.
- **Deployment profiles** let you keep different mod selections for the same
  runner or use separate game folders. Create and manage profiles in Settings;
  switch from Settings or the sidebar. Switching asks for confirmation, disables
  the old profile's mods when the game folder is shared, and deploys the new
  profile's saved selections. Deploying or enabling a mod saves it to the current
  profile; disabling it removes it from that selection. Staged versions are
  shared across profiles. Profiles can also use the same runner executable with
  different game folders; switching still disables the old profile's mods before
  deploying the new selection. Set a runner explicitly in each profile, or leave
  it blank to inherit the current runner or auto-detect it from the folder.
- **VISE**, the native mod loader, can be installed and updated from the
  Dashboard or Settings. Explicit update requests stage the Windows asset
  without a review when it is known; an ambiguous asset still requires a
  choice. A selected override is remembered for future releases. Deployment
  remains separate in the Library.
- **Exclusions** are globs matched against game-relative paths, set globally or
  per mod.
- **Mod Configuration** exports sources, dependencies, deployment status and
  strategies, per-file destinations, exclusions and configuration overrides, and
  conflict choices. Import restores matching staged mods; missing mods, versions,
  or files are reported so you can import them manually. It never deploys or
  changes game files; any manual deployment actions needed to match the backup
  are listed. **Catalog Backup** exports the whole database, including its
  schema version, history, and ownership. Neither includes mod files or
  machine-specific folder paths.
- **Open logs folder** opens the application logs for troubleshooting. Errors
  have a **Copy error** button that copies the message, including any paths.
- Edit Mod and Settings group related controls into labeled sections. Success
  messages appear in an overlay and disappear after eight seconds or when you
  switch views; errors stay visible until dismissed or a retry succeeds.
  The sidebar shows up to two notifications, prioritizing errors; use **Show
  more** for the rest. Long errors have **Details** and retain the full text
  when copied. Unresolved Library diagnostics stay visible until resolved.
- **Activity → Errors** keeps recent errors across restarts, including after
  you dismiss them. Identical errors are combined across time and views, with
  their occurrence count and first/last seen times. The sidebar flags new
  non-minor errors; opening Activity marks them read. The panel stays visible
  when empty. Expand an error for details and possible fixes, or use **Expand
  all** for multiple errors. Use **Clear errors** to remove that history
  separately from successful activity.

Moonpool currently supports one game and profile. Once mods exist, the staging
folder cannot be moved in Settings. To change the game folder, disable managed
mods first.

### Private repositories

Sign in to GitHub from Settings using the GitHub CLI (`gh`), or set an
environment variable: `GITHUB_TOKEN`, `GITLAB_TOKEN`, `GITEA_TOKEN`,
`FORGEJO_TOKEN`, or `CODEBERG_TOKEN`. Self-hosted servers need a host-specific
name, such as `GITLAB_TOKEN_GIT_EXAMPLE_COM`.

## Data and logs

Moonpool always stores its data in AppData, wherever you keep the app:

- Catalog: `%APPDATA%\moonpoolmodmanager\catalog.sqlite3`. A copy is saved
  in `backups\` before each schema upgrade.
- Logs: `%LOCALAPPDATA%\moonpoolmodmanager\logs`.

Data from the earlier `app.modmanager.desktop` folders moves automatically at
startup. If the older version is still open, the move waits until the next
launch.

The catalog backup and the staging folder's `backups/` serve different purposes:
the former protects database migrations, while the latter holds originals from
the game folder. Keep the staging folder if you need those originals.

See [CHANGELOG.md](CHANGELOG.md) for changes and [TODO.md](TODO.md) for the
roadmap.

## License

[MIT](LICENSE). Bundled components are covered by
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

Moonpool is a community project. It is not affiliated with or endorsed by
Rockstar Games or Take-Two Interactive.
