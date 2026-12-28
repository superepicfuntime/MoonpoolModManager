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

The interface is not a source of truth. Views call commands and show their
results or errors.

## Commands

```sh
npm run tauri dev
npm run build
npm run test:frontend
npm run test:ui
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets
```

## Testing

- Rust tests use temporary staging and game folders, never real game data. They
  should verify resulting files, ownership, rollback, and recovery.
- Frontend unit tests cover logic in `src/lib/`.
- Browser workflows drive the interface against a fake backend, so they never
  touch a real catalog.

`npm run test:ui` runs the browser workflows in Microsoft Edge. Add
`-- "part of a name"` to run only matching workflows.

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
the development server reloads the page.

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
`Catalog::migrate`, and raise `SCHEMA_VERSION`.

## Imports

Sources are inspected under `.modmanager/imports/<token>`, which records each
file's size and SHA-256. Staging verifies those hashes before publishing the
version. All archive readers share the same path, duplicate, link, size, and
entry checks.

VISE bundles use a separate filter that keeps only runtime files. The loader is
identified by a catalog flag, so its mod ID can change.

`vmod.json`, `mod.json`, `mods.json`, and `vise.mod.json` are recognized.
The shallowest metadata file wins; multiple files at the same depth are rejected.
`vise.mod.json` also defines the `packages/<id>/` deployment layout. Linked
semantic Git tags take precedence over an archive's packaging suffix; the
comparison strips `-VISE` but preserves genuine prereleases such as `-rc2`.

## Deployment

Planning is read-only. Applying or disabling then:

1. Takes the operation lock, an OS file lock beside the catalog.
2. Writes a journal of every intended change.
3. Records progress in `journal_progress` before touching each file.
4. Verifies each file's hash, then commits ownership and completes the journal
   in one transaction.

A failure rolls back from the journal. Every connection also recovers pending
journals, but only if it can take the operation lock. Otherwise the operation is
still running, possibly in another thread or process, and must be left alone.

Configurations (`paths::is_config`) are always copied, never linked, and have no
ownership record, so they are skipped when they exist, not verified, and left
behind. `release_configs` separates the ones that earlier versions linked.

Ownership records tie each game file to a staged file, its hash, and any backup.
Removing a mod moves its folder to trash before deleting its catalog entries, so
a failure can be undone.

Disabling a staged version with no deployed files records it as disabled without
requiring a game folder. `mod_folders` opens a staged version's `payload/` or a
configured folder-mod source; it validates paths and refuses symbolic-link
directories. The frontend deploys safe plans directly and opens the review only
for conflicts or explicit file review.

## Commands and threads

Commands that use the catalog run off the UI thread and are serialized by a
mutex. Network requests and read-only scans use a cloned catalog without holding
that mutex. The frontend coalesces scans, so repeated focus changes queue at most
one more.

Errors are logged where commands return them. Core code logs through the `log`
crate.

## Git sources

Moonpool checks its own public GitHub release at startup through the Rust
backend. The portable updater verifies `SHA256SUMS.txt` against the named
Windows x64 executable, stages it in AppData, and copies it beside the running
EXE before replacement (so different volumes work). A copy of the current EXE
finishes the update after the parent exits and rolls back on replacement failure.
The helper is never launched from a development build.

- GitHub credentials are sent only to `api.github.com`; other tokens go only to
  the repository's own server.
- Redirects must stay on the provider's hosts. The one exception is GTAHub
  (`git.gtahub.st`), whose release assets redirect to `lucia.st`.
- Unrecognized servers are identified through their version APIs. Prefix a URL
  with `gitlab+`, `gitea+`, or `forgejo+` to choose the provider.
- Versions are compared as SemVer. Anything else needs manual review.
- GitHub repository URLs are reduced to `owner/repo`: tracking queries and
  repository subpages such as `/releases` are removed.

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
   `src-tauri/Cargo.toml`, then run `npm install` and `cargo check` to update the
   lock files.
2. Add a `## <version>` section to `CHANGELOG.md`. It becomes the release notes.
   Preview them with `node scripts/release-notes.mjs v<version>`.
3. Merge to `main`, then push a `v<version>` tag.
4. `.github/workflows/release.yml` repeats the checks, builds and attests the
   portable app, and creates a draft release.
5. Test the app from the draft, then publish it.

Releases contain only the portable app; `bundle.active` is off, so no installer is
built. `scripts/check-portable.ps1` confirms that it needs no extra runtime and
writes only to AppData.

## Branding

`public/moonpool.svg` is the source for all icons. After changing it, regenerate
the 1024px `public/moonpool.png` and the native icons, keeping the 16, 24, 32, 48,
64, 128, and 256px sizes in `icon.ico`.

## Application identifier

The Tauri identifier, `moonpoolmodmanager`, names the data and log folders.
`core/data_folders.rs` moves data from the previous identifier before Tauri
starts. If the move fails, the app keeps using the old catalog. Changing the
identifier again needs another migration step.
