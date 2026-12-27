# Moonpool Mod Manager

Moonpool is a desktop manager for staging, deploying, and rolling back GTA VI
mods. It is built for Windows first, with a Tauri 2 and Rust backend and a React
interface.

It never replaces a file it does not own, or a managed file you edited, without
asking. Originals are backed up and restored when you disable a mod.

## Download

Download the portable app from
[Releases](https://github.com/superepicfuntime/MoonpoolModManager/releases) and
run it. There is nothing to install. It is not code-signed, so Windows SmartScreen
may warn you when you open it.

Moonpool needs 64-bit Windows 10 or 11 and the
[WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/),
which Windows 11 includes.

- **Update:** close Moonpool and replace the file. Your settings are kept.
- **Remove:** use **Disable All** in the Library to remove deployed mods and
  restore your original files. Then delete the app and its
  [data folders](#data-and-logs).

## Run from source

Install Node.js 24 or later, Rust, and the
[Tauri prerequisites](https://tauri.app/start/prerequisites/), then run:

```sh
npm install
npm run tauri dev
```

See [DEVELOPMENT.md](DEVELOPMENT.md) for tests and architecture.

## Getting started

1. Choose a **staging folder** (mod versions and backups) and a **game folder**
   in the setup wizard. Neither may contain the other.
2. Use **Add Mod** to import a mod, then review its ID, name, version, and
   destinations. Staging does not change the game folder.
3. Use **Deploy** in the Library, review the plan, and apply it.

## Adding mods

| Source | Details |
| --- | --- |
| Git release | GitHub, GitLab, Gitea, Forgejo, and Codeberg, including self-hosted servers |
| Archive | `.zip`, `.vmod`, `.7z`, and `.rar` |
| Local folder | Watched for changes after import |
| Standalone file | `.asi` or `.dll` |

- Imports are limited to 2 GB uncompressed and 10,000 entries. Links, path
  traversal, encrypted archives, and multipart RAR files are rejected.
- Known folders such as `plugins/` and `scripts/` are mapped automatically.
  Documentation and other non-runtime files are excluded unless you choose a
  destination for them.
- Staged versions are read-only and never change. Updates reuse your earlier
  destinations and exclusions.
- Repository downloads are deleted once staged, because the version keeps its
  own copy of the archive. Abandoned downloads and import reviews are removed at
  startup after seven days.

## Deploying

- Moonpool hard links files when both folders share a volume and copies them
  otherwise. You can require hard links, copies, or symbolic links globally or
  per mod. Symbolic links may need Windows Developer Mode.
- Unowned files, edited files, and files owned by another mod must be resolved
  before a plan can be applied. Existing configuration files are preserved.
- If an operation fails or the app closes partway through, its changes are
  rolled back.
- **Deploy All** deploys dependencies first and retries only what failed.
  Missing or incompatible dependencies warn but do not block.
- **Versions** switches to or removes a staged version. **Disable** removes a
  mod's files but keeps its staged versions.

## Keeping mods healthy

- Deployed files are checked against their recorded hashes when the Library
  opens or regains focus, and with **Verify Files**.
- **Review deployed changes** can restore changed staged files, but only from a copy whose
  hash matches. It never overwrites game files.
- Linked repositories are checked at startup and on request. Folder mods are
  compared with their source folder. Nothing is staged without your review.

## Settings

- **Launch Game** detects LARP and Vodka launchers near the game folder, or uses
  an executable or Steam URL that you choose.
- **VISE**, the native mod loader, can be installed and updated from the
  Dashboard or Settings.
- **Exclusions** are globs matched against game-relative paths, set globally or
  per mod.
- **Mod Configuration** exports repositories, exclusions, dependencies, and
  strategies. **Catalog Backup** exports the whole database. Neither includes
  mod files.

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

See [CHANGELOG.md](CHANGELOG.md) for changes and [TODO.md](TODO.md) for the
roadmap.

## License

[MIT](LICENSE). Bundled components are covered by
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

Moonpool is a community project. It is not affiliated with or endorsed by
Rockstar Games or Take-Two Interactive.
