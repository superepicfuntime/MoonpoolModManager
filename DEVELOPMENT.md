# Development

## Structure

| Path | Contents |
| --- | --- |
| `src/` | React 19 and TypeScript interface, built with Vite, Tailwind CSS 4, and shadcn/ui |
| `src/views/` | One file per navigation tab |
| `src/components/library/` | Library table and dialogs; `library-view.tsx` owns their state |
| `src/lib/` | Typed command adapters and pure helpers |
| `src-tauri/src/core/` | Filesystem, archive, catalog, and source operations, independent of Tauri |
| `src-tauri/src/commands/` | Thin Tauri adapters that return typed errors |
| `tests/ModManager.Tests/` | Frontend unit tests and browser workflows |
| `scripts/` | Release-note and portable-build checks |

The interface is not a source of truth. Views call commands and show their
results or errors. See [AGENTS.md](AGENTS.md) for contributor rules and
[TODO.md](TODO.md) for the roadmap.

Edit Mod and Settings group controls under labeled headings. Library version cleanup
uses the existing individual removal command after a single UI confirmation,
preserving the selected and enabled versions. Each operation remains individually
rollback-safe; partial failures are reported and the remaining list is refreshed.

`core/mod_settings.rs` resolves configuration files for the current profile and
version from explicit/import metadata and known configuration destinations.
It reads deployed copies without modifying immutable staging, verifies archive
or staged defaults against stored hashes, and saves explicit text changes with
backups and hash conflict detection. Generated game configuration is linked only
when its filename or parent matches the mod ID and no other mod claims it.
The native configuration text editor overlays lightweight syntax colors without
changing input behavior. Automatic update deployment reserves the mod through
planning and applying so a manual action cannot race it.
Configuration editing is text-only; syntax highlighting is independent of
file mutations and preserves the original text.
`core/config_merge.rs` performs additive INI/CFG merges by section and key.
Existing values and comments are never replaced; merge writes reuse the
mod-settings backup and stale-hash checks.

`ErrorNotice` and `ErrorRecorder` persist UI failures to `error_history` through
the catalog command; identical failures are grouped until history is cleared. The
Activity Errors panel reads this separately from successful history, and can
clear it without clearing that history. Success notices expire after eight
seconds or when the user changes views; errors remain until dismissal or a
successful retry. `FeedbackHost` renders them outside the layout flow, inside
the current modal when applicable; global feedback is anchored above Launch Game
in the sidebar. Failed Settings and Edit Mod saves can revert to their last
saved drafts without issuing another backend mutation. The sidebar tracks unread errors using a
local cursor; opening Activity marks the latest recorded occurrence as read.
Minor validation errors retain their notification and history entry but are not
included in the sidebar unread count.

Deployment activity is tracked in the React command adapter for immediate UI
feedback and by a catalog-side file lock for cross-process launch protection.
`Catalog::deployment_guard` lets launch report active deployments without
blocking; `launch_game` holds the guard while spawning so an active deployment
cannot race with it. The corresponding runner is checked for known launchers;
an open launcher alone does not mean the game is running.

Mod website parsing lives in `core/web_sources.rs` independently of Tauri.
Experimental discovery uses `core/discovery.rs`: VISE's public listing API and
GTA6Mods' public list endpoint are queried independently; source failures do
not discard other results. The UI hands selected URLs to normal Add Mod review.
Git links found on supported pages take precedence; GTA6Modding is update-only.
API-backed pages can link to another supported mod page (for example VISE to
GTA6Mods.site); Git discovery follows those links with cycle and depth limits.
Direct public downloads are validated by host and optional SHA-256; websites
that require sign-in or browser challenges surface a manual import fallback.
Dependency links such as VISE requirements are ignored when identifying a mod's
own Git repository. Dashboard update requests run concurrently.

Old-version cleanup is computed in the core from `version_files.size_bytes`.
It preserves the latest version and every version selected or enabled in any
profile, including inactive profiles. The UI uses the same usage and threshold
for Dashboard warnings and opt-in automatic cleanup; manual cleanup still asks
for one confirmation.

## Commands

```sh
npm run tauri dev
npm run build
npm run test:frontend
npm run test:ui
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --locked -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --locked
```

## Testing

- Rust tests use temporary staging and game folders, never real game data. They
  should verify resulting files, ownership, rollback, and recovery.
- Frontend unit tests cover logic in `src/lib/`.
- Browser workflows drive the interface against a fake backend, so they never
  touch a real catalog.

Native drag-and-drop paths are handled by the Tauri webview event. The React
fallback handles browser file drops when a path is exposed; unsupported browser
drops direct users to the picker. Both paths go through the normal import review.

`npm run test:ui` runs the browser workflows in Microsoft Edge. Add
`-- "part of a name"` to run only matching workflows. Run `npm ci` first to
install the versions pinned by `package-lock.json`.

To run them in an MCP browser instead, start `npm run dev`, open
`http://localhost:1420/` with Playwright access, and run:

```js
const load = (name) => page.evaluate(async (name) => (await fetch(`/tests/ModManager.Tests/ui/${name}`)).text(), name)
const mock = await load("mock-backend.js")
const workflows = await load("workflows.js")
await page.addInitScript({ content: mock })
return await new Function(`${workflows}\nreturn runWorkflows`)()(page)
```

Every result should be `ok`. Do not edit source files during a run, because
the development server reloads the page. The standalone `npm run test:ui`
command starts its own Vite server on port 1430.

To test the native app without touching your catalog, build it with another
identifier:

```sh
npm run tauri -- build --debug --no-bundle --config '{"identifier":"moonpoolmodmanager.uitest"}'
```

## Storage

The catalog is `catalog.sqlite3` in the OS application-data folder. The staging
folder contains:

| Path | Contents |
| --- | --- |
| `<id>/<version>/payload/` | Read-only staged files |
| `<id>/<version>/source/` | Original archive |
| `backups/` | Preserved game files |
| `.modmanager/` | Downloads, import reviews, and trash |

`Catalog::connect` applies migrations in a transaction, after backing up the
database. To add one, create the SQL file in `core/migrations/`, apply it in
`Catalog::migrate`, and raise `SCHEMA_VERSION`. The current schema is 25; error
history is stored in `error_history`, and explicit ownership precedence in
`ownership_priority`. These database backups live
beside the catalog; `backups/` in the staging folder contains game originals.

Deployment profiles use the `active_profile` SQLite view for profile-scoped
queries. Staged mods remain global; `profile_selections` stores each profile's
desired mod versions, and switching suspends the old selection only when game
folders or normalized runner executables are shared. Runner overrides are stored
per profile alongside launch arguments; auto-detected launchers are resolved
from each profile's folder. Profile switching rolls back completed actions on
failure.

Portable configuration schema 2 includes mod sources and status, per-version
file decisions, and ownership rules. It accepts schema 1 without clearing fields
that older backups did not include. Import validates paths and conflicts before
changing catalog metadata, reports missing payloads, and never deploys to the
game folder. Database catalog backups remain SQLite snapshots, not archives.

## Imports

Sources are inspected under `.modmanager/imports/<token>`, which records each
file's size and SHA-256. Staging verifies those hashes before publishing the
version. All archive readers share the same path, duplicate, link, size, and
entry checks.

Built-in exclusions identify installation scripts and documentation, but
preserve asset extensions even under `docs/` or `examples/`. The inspection
and edit APIs distinguish built-in exclusions from user rules and explicit
overrides; the UI hides built-in exclusions by default while keeping explicit
overrides visible. The same rule is applied when planning a deployment.

VISE bundles use a separate filter that keeps only runtime files. The loader is
identified by a catalog flag, so its mod ID can change.

`vmod.json`, `mod.json`, `mods.json`, and `vise.mod.json` are recognized.
The shallowest metadata file wins; multiple files at the same depth are rejected.
`vise.mod.json` also defines the `packages/<id>/` deployment layout. Linked
semantic Git tags take precedence over an archive's packaging suffix; the
comparison strips `-VISE` but preserves genuine prereleases such as `-rc2`.

`version_files.config_override` stores explicit configuration decisions per
version. `paths::config_for` applies overrides before automatic detection;
manual choices are reused by import decisions. Configuration detection includes
common config extensions and likely text names such as `rv_config.txt`, but
excludes manifests and documentation examples. This behavior ships in 1.1.2.

`Inspection.metadata` distinguishes absent fields from explicitly empty ones.
Updates preserve previous dependency and exclusion choices when metadata omits
them; bulk updates pause when declared metadata changes. Manifest destinations
and configuration file patterns are validated before inspection completes. This behavior ships in 1.2.0.

`min_vise_version` and `max_vise_version` are merged into a `vise` dependency
with inclusive bounds. Folder update suggestions skip already staged patch
versions. Explicit VISE updates stage a recognized Windows asset without review;
manual asset choices are remembered as version-independent filename patterns.
Deployment remains a separate action. Modified-only updates do not bypass the
manual review and deployment flow for any mod.

## Deployment

Planning is read-only. Applying or disabling deployed files then:

1. Takes the operation lock, an OS file lock beside the catalog.
2. Writes a journal of every intended change.
3. Records progress in `journal_progress` before touching each file.
4. Verifies each file's hash, then commits ownership and completes the journal
   in one transaction.

A failure rolls back from the journal. Every connection also recovers pending
journals, but only if it can take the operation lock. Otherwise the operation is
still running, possibly in another thread or process, and must be left alone.

Configurations (`paths::config_for`) are always copied, never linked, and have no
ownership record, so they are skipped when they exist, not verified, and left
behind. `release_configs` separates the ones that earlier versions linked.

Ownership records tie each game file to a staged file, its hash, and any backup.
Removing a mod moves its folder to trash before deleting its catalog entries, so
a failure can be undone.

Disabling a staged version with no deployed files records it as disabled without
requiring a game folder. `mod_folders` opens a staged version's `payload/` or a
configured folder-mod source; it validates paths and refuses symbolic-link
directories. The frontend deploys safe plans directly and opens a review for
conflicts. File review remains available separately for verification and reset.

`ownership::ownership_conflicts` compares current non-disabled versions and
recorded ownership by case-insensitive game-relative path; configurations are
excluded. It returns both unresolved conflicts and saved resolutions, so the
Library can suppress warning badges while keeping resolved entries editable in
diagnostics. `ownership_priority` records the previous and overriding mod for
each destination; `restore=0` represents an explicit choice to keep the current
owner. The review UI groups conflicts by owner and can apply a winner to every
file in that group, while preserving individual overrides.

`dependencies::warnings` includes compatible staged or disabled
versions and explicit ID/name matches. The Library diagnostics view is read-only
until the user chooses an edit, deployment, or dependency-ID replacement.

## Commands and threads

Commands that use the catalog run off the UI thread and are serialized by a
mutex. Network requests and read-only scans use a cloned catalog without holding
that mutex. The frontend coalesces scans, so repeated focus changes queue at most
one more.

Errors are logged where commands return them. Core code logs through the `log`
crate.

## Git sources

- GitHub credentials are sent only to `api.github.com`; other tokens go only to
  the repository's own server.
- Redirects must stay on the provider's hosts. The one exception is GTAHub
  (`git.gtahub.st`), whose release assets redirect to `lucia.st`.
- Unrecognized servers are identified through their version APIs. Prefix a URL
  with `gitlab+`, `gitea+`, or `forgejo+` to choose the provider.
- Versions are compared as SemVer. Anything else needs manual review.
- GitHub repository URLs are reduced to `owner/repo`: tracking queries and
  repository subpages such as `/releases` are removed.
- Update attempts are recorded in `update_checks` (including failures), so the
  interface can show the latest attempt and per-repository errors.

## Moonpool updates

Moonpool checks its own public GitHub release at startup through the Rust
backend. The portable updater verifies `SHA256SUMS.txt` against the named
Windows x64 executable, stages it in AppData, and copies it beside the running
EXE before replacement (so different volumes work). A copy of the current EXE
finishes the update after the parent exits and rolls back on replacement failure.
The helper is never launched from a development build. The updater checks stable
releases only; it does not offer prereleases.

New releases publish `Moonpool.exe` without a version suffix. The updater
prefers that asset and accepts the legacy `Moonpool_<version>_x64-portable.exe`
name for older releases. Versions through 1.2.0 only recognize the legacy name,
so their users must download the stable executable manually once. The helper
waits for a readiness marker from the new app before removing its backup; a
failed launch restores the previous executable. Confirmed backups left by a
cleanup failure are retried on the next successful launch.

## Security settings

`tauri.conf.json` sets a content security policy that allows only bundled
assets and Tauri IPC. Inline styles are allowed because Radix needs them. New
remote content requires a policy change.

## Repository

`main` is the default branch. Changes reach it through a pull request that
passes the **Checks** job; pull requests are squashed, and their branches are
deleted. Force pushes and deleting `main` are blocked, and `v*` tags cannot be
moved or deleted. Repository admins can bypass these rules.

**Checks** (`.github/workflows/ci.yml`) builds the interface and runs every test,
format check, and lint on Windows. Dependabot proposes updates monthly.

### Releasing

1. Set the same version in `package.json`, `src-tauri/tauri.conf.json`, and
   `src-tauri/Cargo.toml`. Use `npm version <version> --no-git-tag-version` to
   update the npm manifest and lockfile, and `cargo check --manifest-path
   src-tauri/Cargo.toml` to update the Cargo lockfile.
2. Add a `## <version>` section to `CHANGELOG.md`. It becomes the release notes.
   Preview them with `node scripts/release-notes.mjs v<version>`.
3. Merge to `main`, then push a `v<version>` tag.
4. `.github/workflows/release.yml` builds and attests the portable app and
   creates a draft release. The PR/main **Checks** workflow runs the full test
   suite, formatting, and lint; tags do not repeat it. Release builds cache
   their Rust release artifacts separately from CI's debug artifacts.
5. Test the app from the draft, then publish it.

The portable EXE is the only application artifact; releases also include the
license, third-party notices, and SHA-256 checksum. `bundle.active` is off, so
no installer is built. `scripts/check-portable.ps1` confirms that the app needs
no extra runtime and writes only to AppData.

### Windows application signing investigation

Moonpool currently publishes an unsigned portable EXE and a GitHub build
attestation. The attestation is provenance, not an Authenticode signature; it
does not prevent SmartScreen warnings. Since Moonpool is public open source and
distributed as a standalone EXE, the recommended next step is to apply to
[SignPath Foundation](https://signpath.org/apply), which offers free signing for
qualifying projects. Its [GitHub integration](https://docs.signpath.io/trusted-build-systems/github)
uses a workflow artifact and an approved signing policy.

[Microsoft's signing guidance](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options)
also lists Azure Artifact Signing (formerly Trusted Signing) as a paid option
for non-Store distribution; individual eligibility is currently limited to the
USA and Canada. Traditional OV certificates are another option. EV certificates
no longer bypass SmartScreen. [SmartScreen reputation](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation)
may still show warnings for new signed binaries; use a consistent publisher
identity across releases. The Microsoft Store avoids those warnings for MSIX
packages, but this project intentionally ships a portable EXE, not an installer.

Implementation remains separate from this investigation: apply/confirm
eligibility, configure a signing policy and GitHub secret, sign the built EXE
before computing the final checksum and attestation, then verify the signature
and timestamp. Do not commit certificates or private keys.

## Branding

`public/moonpool.svg` is the source for all icons. After changing it, regenerate
the 1024px `public/moonpool.png` and the native icons, keeping the 16, 24, 32, 48,
64, 128, and 256px sizes in `icon.ico`.

## Application identifier

The Tauri identifier, `moonpoolmodmanager`, names the data and log folders.
`core/data_folders.rs` moves data from the previous identifier before Tauri
starts. If the move fails, the app keeps using the old catalog. Changing the
identifier again needs another migration step.
