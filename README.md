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
   destinations. Successful staging returns to Library and does not change the game folder.
3. Use **Deploy** in the Library. It applies immediately unless a conflict
   needs your decision.

Use **Mod settings** in the Library to edit detected configuration files, choose
the primary file, or opt into automatic new defaults. The Library flags new
defaults when they are available. VISE runtime data under `scripts/.data/` is
never linked as mod configuration.
See [mod configuration](docs/settings.md#mod-configuration) for editing,
verified defaults, and backups.

## Adding mods

Moonpool can import Git releases, supported mod websites, archives, local
folders, and standalone files. The experimental Discovery page can prefill
Add Mod and loads default results on your first visit each session; verify
third-party publishers and files independently.

See [adding mods and supported sources](docs/mods.md#adding-mods) for import
rules, exclusions, and source handling.

### Mod metadata

Use `vmod.json` at the archive root for standard mods, or `vise.mod.json` for
VISE packages. `mods.json` is supported for script-only mods, not as a
universal format. See [mod metadata](docs/mods.md#mod-metadata) for examples and
supported dependency ranges.

## Deploying

Use **Deploy** in the Library to apply a mod. Conflicts need an explicit
choice; configuration files are separate from managed files. See
[deployment and conflicts](docs/mods.md#deploying) for ownership, file modes,
versions, and Library actions.

## Keeping mods healthy

Use **Verify Files**, update checks, and rollback when needed. See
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

- Catalog: `%APPDATA%\moonpoolmodmanager\catalog.sqlite3`. A copy is saved
  in `backups\` before each schema upgrade.
- Logs: `%LOCALAPPDATA%\moonpoolmodmanager\logs`.

Data from the earlier `app.modmanager.desktop` folders moves automatically at
startup. If the older version is still open, the move waits until the next
launch.

The catalog backup and the staging folder's `backups/` serve different purposes:
the former protects database migrations, while the latter holds originals from
the game folder. Keep the staging folder if you need those originals.

See the [documentation index](docs/README.md) for topic guides,
[CHANGELOG.md](CHANGELOG.md) for changes, and [TODO.md](TODO.md) for the
roadmap.

## License

[MIT](LICENSE). Bundled components are covered by
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

Moonpool is a community project. It is not affiliated with or endorsed by
Rockstar Games or Take-Two Interactive.
