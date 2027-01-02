# Development

[Setup](#setup) · [Commands](#commands) · [Testing](#testing) ·
[Architecture](#architecture) · [Repository](#repository) ·
[Releasing](#releasing) · [Branding](#branding) ·
[Application identifier](#application-identifier)

## Setup

See [Run from source](README.md#run-from-source) for prerequisites and the
first local run. Run `npm ci` before the commands below to install the pinned
dependencies.

## Structure

| Path | Contents |
| --- | --- |
| `src/` | React 19 and TypeScript interface, built with Vite, Tailwind CSS 4, and shadcn/ui |
| `src/views/` | One file per navigation tab |
| `src/components/library/` | Library table and dialogs; `library-view.tsx` owns their state |
| `src/lib/` | Typed command adapters and pure helpers |
| `public/` | Static frontend assets and branding |
| `docs/` | User topic guides and architecture details |
| `src-tauri/src/core/` | Filesystem, archive, catalog, and source operations, independent of Tauri |
| `src-tauri/src/commands/` | Thin Tauri adapters that return typed errors |
| `compat/` | Bundled declarative mod asset and dependency compatibility rules |
| `tests/ModManager.Tests/` | Frontend unit tests and browser workflows |
| `scripts/` | Release-note and portable-build checks |

Tauri keeps its configuration, capabilities, and icons under `src-tauri/`;
Vite writes frontend output to `dist/`. The `release/` folder is generated
for distribution. Keep generated output out of version control.

The interface is not a source of truth. Views call commands and show their
results or errors. See [AGENTS.md](AGENTS.md) for contributor rules and
[TODO.md](TODO.md) for the roadmap.

See [architecture and implementation details](docs/architecture.md) for
feature notes and the core design, and the [documentation index](docs/README.md)
for user guides. The [Moonpool agent guide](docs/dev/Moonpool.md) can be
imported into mod projects and is also the reference for validating this
repository's changes through MCP and desktop/UI automation.

## Commands

```sh
npm run tauri dev
npm run build
npm run test:frontend
npm run test:release-notes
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
- Generated configuration tests stage and deploy into disposable folders, then
  create files after deployment to exercise exact and suffixed filenames,
  nested/custom mod folders, and shared-folder or other-mod exclusions.
- Release-note tests exercise version matching and status-comment filtering
  against temporary fixture projects.

Native drag-and-drop paths are handled by the Tauri webview event. The React
fallback handles browser file drops when a path is exposed; unsupported browser
drops direct users to the picker. Both paths go through the normal import review.

`npm run test:ui` runs the browser workflows in Microsoft Edge. Add
`-- "part of a name"` to run only matching workflows. It starts its own Vite
server on port 1430. Run `npm ci` first to install the pinned dependencies.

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

### MCP validation from this repository

For changed behavior, use the [Moonpool MCP and desktop/UI guide](docs/dev/Moonpool.md)
to validate the actual feature when MCP is available. Prefer the existing
browser workflows with their fake backend, or the isolated native identifier
above with temporary folders, before touching a live installation. Record
what changed, what was actually exercised, and any tool or environment
limitation; do not report unperformed checks as passed.

If a live deployment is needed, ask before modifying it, back up the affected
catalog and files, and verify that the backups exist and can be restored before
proceeding. The guide describes the backup procedure and when to stop. Do not
manually copy into the game folder or edit Moonpool's database to bypass an
unavailable integration. The user's authorization to use MCP for validation
does not authorize unrelated mods, game launch, or irreversible operations.

## Architecture

See [architecture and implementation details](docs/architecture.md) for the
core design and feature notes. Key sections:

- <a id="storage"></a>[Storage](docs/architecture.md#storage)
- <a id="imports"></a>[Imports](docs/architecture.md#imports)
- <a id="deployment"></a>[Deployment](docs/architecture.md#deployment)
- <a id="commands-and-threads"></a>[Commands and threads](docs/architecture.md#commands-and-threads)
- <a id="git-sources"></a>[Git sources](docs/architecture.md#git-sources)
- <a id="moonpool-updates"></a>[Moonpool updates](docs/architecture.md#moonpool-updates)
- <a id="security-settings"></a>[Security settings](docs/architecture.md#security-settings)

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
   update the npm manifest and lockfile, and
   `cargo check --manifest-path src-tauri/Cargo.toml` to update the Cargo lockfile.
2. Add a `## <version>` section to `CHANGELOG.md`. It becomes the release notes.
   For unpublished versions, use `<!-- Release status: Unreleased; ... -->`
   below the heading; this is excluded from generated release notes. Remove it
   when that version is published. Preview the notes with
   `node scripts/release-notes.mjs v<version>`.
3. Merge to `main`, then push a `v<version>` tag.
4. `.github/workflows/release.yml` builds and attests the portable app and
   creates a draft release. The PR/main **Checks** workflow runs the full test
   suite, formatting, and lint; tags do not repeat it. Release builds cache
   their Rust release artifacts separately from CI's debug artifacts.
5. Verify the draft asset's checksum and attestation, smoke-test the executable,
   then publish it.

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
the 1024px `public/moonpool.png`, the GitHub image `public/moonpool-github.png`,
and the native icons, keeping the 16, 24, 32, 48, 64, 128, and 256px sizes in
`src-tauri/icons/icon.ico`.

## Application identifier

The Tauri identifier, `moonpoolmodmanager`, names the data and log folders.
`core/data_folders.rs` moves data from the previous identifier before Tauri
starts. If the move fails, the app keeps using the old catalog. Changing the
identifier again needs another migration step.
