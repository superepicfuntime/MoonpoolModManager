# Moonpool Mod Manager

Moonpool is a Windows desktop manager for staging, deploying, and rolling back
GTA VI mods. It uses Tauri 2 and Rust for filesystem operations and React for
the interface.

It never replaces an unowned file or a managed file you edited without asking.
Originals are backed up and restored when you disable a mod unless you choose
to keep your edits. Configuration files are separate: deployment creates missing
files and can optionally carry your values into new templates. Replacing saved
values requires an explicit choice in Mod settings.

[Download](#download) · [Run from source](#run-from-source) ·
[Getting started](#getting-started) · [Adding mods](#adding-mods) ·
[Keeping mods healthy](#keeping-mods-healthy) · [Settings](#settings) ·
[Data and logs](#data-and-logs) · [Documentation](docs/README.md)

## Download

Download the portable app from
[Releases](https://github.com/superepicfuntime/MoonpoolModManager/releases) and
run it. There is nothing to install. It is not code-signed, so Windows
SmartScreen may warn you when you open it.

Moonpool needs 64-bit Windows 10 or 11 and the
[WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/),
which Windows 11 includes.

- **Update:** Moonpool checks for new releases at startup. Use **Settings** to
  check manually, download and verify an update, then restart to install it.
  Your settings and mods stay in place. You can also replace the EXE manually.
  Versions before 1.1.0 need one manual update to get the in-app updater.
  Open **Changelog** beside the version at the bottom of the sidebar to see
  what changed, without leaving the app.
- The portable download is named **`Moonpool.exe`**. Updates replace the running
  file under its existing name; the previous executable is kept only until the
  replacement launches successfully. If upgrading from 1.2.0 or earlier,
  download `Moonpool.exe` manually once to adopt the stable filename.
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
also work. Navigating to a new view clears forward history. Dialog titles and
close controls stay visible while scrolling long content; Discovery uses a
third column on wide windows.

1. Choose a **staging folder** (mod versions and backups) and a **game folder**
   in the setup wizard. Neither may contain the other.
2. Use **Add Mod** to import a mod, then review its ID, name, version, and
   destinations. Successful staging returns to Library without changing the
   game folder.
3. Use **Deploy** in the Library. It applies immediately unless a conflict
   needs your decision.

Use **Mod settings** in the Library to edit configuration files, choose the
primary file, or opt into automatic updates. The Library flags new settings;
the merge preview highlights only new settings and their values. After
deployment, Moonpool also checks mod-specific folders and names matching
deployed files for generated configuration (`Example.asi` matches
`Example.ini` and `Example-settings.ini`). Shared folders alone do not
identify a mod, and files claimed by another mod are not linked. VISE runtime
data under `scripts/.data/` is never linked as mod configuration. See
[mod configuration](docs/settings.md#mod-configuration) for previews, backups,
and replacing saved values.

## Adding mods

Moonpool can import Git releases, supported mod websites (including
GTA6-Mods.io), archives, local folders, and standalone files. The experimental Discovery page can prefill
Add Mod and loads default results on your first visit each session; verify
third-party publishers and files independently. Enable **Hide Installed** to
omit mods already in your catalog; Discovery shows taller image previews.
Curated Git results include SuperEpicFuntime's public GTA VI mods and prefer
Windows/VISE forks over Linux/PengVIn-only originals.
Import review automatically
maps `addon-packs/` and `mods/addon-packs/` to `mods/addon-packs/`.
Companion files beside a root script or plugin keep their relative paths under
`scripts/` or `plugins/`.
Existing staging folders are recovered automatically as staged mods, with
per-version records that preserve their sources and file decisions.
Linux-only releases are filtered. Discovery shows a runner compatibility icon
only when a source confirms support for your configured runner; it never blocks
an import. VISE includes ViceHook compatibility.
Known Git URLs entered as manual sources are linked automatically. Imports can
offer optional mod files through compatibility rules, and optional dependencies
do not prevent deployment.

See [adding mods and supported sources](docs/mods.md#adding-mods) for import
rules, exclusions, manual downloads, and source handling.

### Mod metadata

Use `vmod.json` at the archive root for standard mods, or `vise.mod.json` for
VISE packages. `mods.json` is also accepted for native and mixed packages;
unusable metadata warns without blocking import. See [mod metadata](docs/mods.md#mod-metadata) for examples and
supported dependency ranges.

## Deploying

Use **Deploy** in the Library to apply a mod. Conflicts need an explicit
choice; configuration files are separate from managed files. See
[deployment and conflicts](docs/mods.md#deploying) for ownership, file modes,
versions, and Library actions.

## Keeping mods healthy

Use **Verify Files**, update checks, and rollback when needed. Activity can
clear a single error without clearing the rest. Library bulk update failures
are shown in place without adding entries to Activity Errors. **Launch Game**
locks immediately and waits 10 seconds for the executable to open before
switching to process detection. The Dashboard snapshot follows recently changed
mods; Activity identifies each mod by name. Confirmations use silent,
Moonpool-styled dialogs. See
[updates and rollback](docs/mods.md#keeping-mods-healthy) for folder updates,
automatic deployment, and shareable mod lists.

## Settings

Manage profiles, launch settings, exclusions, backups, and diagnostics in
Settings. See [settings and mod configuration](docs/settings.md) for details.

### Private repositories

GitHub CLI sign-in and provider tokens are described in
[private repositories](docs/settings.md#private-repositories).

## Data and logs

Moonpool always stores its data in AppData, wherever you keep the app:

- Catalog: `%APPDATA%\moonpoolmodmanager\catalog.sqlite3`. Before upgrading an
  existing database, Moonpool saves a copy in `backups\`.
- Logs: `%LOCALAPPDATA%\moonpoolmodmanager\logs`.

Data from the earlier `app.modmanager.desktop` folders moves automatically at
startup. If the older version is still open, the move waits until the next
launch.

The catalog backup and the staging folder's `backups/` serve different purposes:
the former protects database migrations, while the latter holds originals from
the game folder. Keep the staging folder if you need those originals.

See the [documentation index](docs/README.md) for topic guides,
[CHANGELOG.md](CHANGELOG.md) for release history, and [TODO.md](TODO.md) for
the roadmap.

## License

[MIT](LICENSE). Bundled components are covered by
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

Moonpool is a community project. It is not affiliated with or endorsed by
Rockstar Games or Take-Two Interactive.
