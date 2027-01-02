# Architecture

See [Development](../DEVELOPMENT.md) for setup, commands, tests, and release
procedures, or the [documentation index](README.md) for user guides.

[Feature notes](#feature-implementation-notes) · [Storage](#storage) ·
[Imports](#imports) · [Deployment](#deployment) ·
[Commands and threads](#commands-and-threads) · [Git sources](#git-sources) ·
[Moonpool updates](#moonpool-updates) · [Security settings](#security-settings)

## Feature implementation notes

Edit Mod and Settings group controls under labeled headings. Library version
cleanup uses the existing individual removal command after a single UI
confirmation, preserving the selected and enabled versions. Each operation
remains individually rollback-safe; partial failures are reported and the
remaining list is refreshed.
Dialogs keep their title and close control visible while the content scrolls.
Activity headers place actions beside descriptions when space allows, and
Discovery adds a third result column on wide windows. Import and edit
destination controls wrap instead of shrinking the text field below 120px.
Overlay scrollbars use corner insets for the window and rounded containers;
drag calculations use the same track geometry as rendering.

`core/mod_settings.rs` resolves configuration files for the current profile and
version from explicit/import metadata and known configuration destinations.
It reads deployed copies without modifying immutable staging, verifies archive
or staged defaults against stored hashes, and saves explicit text changes with
backups and hash conflict detection. Generated game configuration is linked only
when its filename or folder matches the mod ID, or a deployed file's filename
or mod-specific folder; shared folders alone do not identify a mod, and files
claimed by another mod are not linked. The generated scan extends deeper only
into matching folders and also scans custom deployment folders; it skips
symlinks and VISE runtime data.
Ownership for the active profile is read once per scan, rather than checked
for each staged file. Shared scans are reused across enabled mods.
`paths::vise_runtime_data` excludes `scripts/.data/` and `bin/scripts/.data/`
from generated discovery and explicit configuration overrides.
The native configuration text editor overlays lightweight syntax colors without
changing input behavior. Automatic update deployment reserves the mod through
planning and applying so a manual action cannot race it.
Configuration editing is text-only; syntax highlighting is independent of
file mutations and preserves the original text.
`core/config_merge.rs` transfers INI/CFG values by section and key into the new
default template and recursively transfers JSON values while retaining the
template's key order. Existing values are preserved; old comments and layout
are not mixed into the new template. Missing INI keys are preserved in a labeled
section. Merge writes reuse the mod-settings backup and stale-hash checks.
Per-mod primary file and automatic merge choices are stored in `settings`.
Deployment calls the same template transfer only when opted in and records a
backup and history entry; the Library checks verified defaults for a badge.
Merge previews list only new setting names and values; backup previews retain
the full text diff. Users can explicitly replace saved values with the verified
new template instead of carrying them over.
Configuration backup paths retain each file's relative path and UUID; legacy
UUID-plus-basename backups are listed only when the basename is unambiguous.
`similar` provides line diffs for backup previews without modifying files.
Rollback candidates come from successful profile-scoped deployment history, not
version ordering alone. Shareable mod lists are read-only comparisons; importing
one never stages or deploys third-party files.

`ErrorNotice` and `ErrorRecorder` persist UI failures to `error_history` through
the catalog command; identical failures are grouped until history is cleared. The
Activity Errors panel reads this separately from successful history, and can
clear it without clearing that history. Success notices expire after eight
seconds or when the user changes views; errors remain until dismissal or a
successful retry. `FeedbackHost` renders them outside the layout flow, inside
the current modal when applicable; global feedback is anchored above Launch Game
in the sidebar. Failed Settings and Edit Mod saves can revert to their last
saved drafts without issuing another backend mutation. The sidebar tracks
unread errors using a local cursor; opening Activity marks the latest recorded
occurrence as read.
Confirmations use a themed in-app Radix dialog with custom buttons and safe
cancel focus; they never open an operating-system popup or play a system sound.
Dashboard snapshot IDs are
ordered by profile-scoped mod activity with import dates as a fallback; Activity
resolves current mod names when available and preserves IDs for removed mods.
Library bulk update checks and staging failures are shown in their UI without
recording Activity errors; per-mod update checks still retain their status in
`update_checks`, and individual or Dashboard checks can still record errors.
Minor validation errors retain their notification and history entry but are not
included in the sidebar unread count.

Deployment activity is tracked in the React command adapter for immediate UI
feedback and by a catalog-side file lock for cross-process launch protection.
`Catalog::deployment_guard` lets launch report active deployments without
blocking; `launch_game` holds the guard while spawning so an active deployment
cannot race with it. The corresponding runner is checked for known launchers;
an open launcher alone does not mean the game is running. The UI locks launch
immediately; a successful spawn starts a 10-second grace period in the shared
catalog launch cache and UI. Process detection is suppressed during that period,
then refreshed to unlock or show a running game. Failed spawns do not start it.

Mod website parsing lives in `core/web_sources.rs` independently of Tauri.
Experimental discovery uses `core/discovery.rs`: VISE, GTA6Mods.site, GTA6-Mods.io,
and Git repositories are queried independently; GTA6 Mods FR is also searched
when available. Failures from a source do not discard other results, and
explicitly selecting a failed source shows its error. The UI hands selected URLs
to normal Add Mod review.
Curated Git repositories are checked concurrently before pagination; confirmed
404 or 410 responses remove entries, while network and rate-limit failures keep
them visible to avoid hiding valid links. Availability and meaningful README
details are briefly cached per catalog; transient failures and empty details
are retried. Website API and HTML responses are reused only within a single
Git fallback operation, so a later update check starts fresh.
Folder update checks query only folder mods, without running configuration
discovery for unrelated mods. Library focus events share in-flight verification
and folder scans instead of queueing redundant follow-up scans; explicit
refreshes still run after mutations. Deployment verification hashes a managed
hard link once only when the staged and deployed paths identify the same
physical file; copies are checked independently.
Internal diagnostics and mod-list operations use a basic catalog listing;
only Library-facing listing adds generated-configuration discovery and new
default checks. Deployment planning and verification reuse the ownership
record within a destination check, and dependency suggestions share candidate
versions across one diagnostics call. Ownership diagnostics read active-profile
priorities once when an owned destination has other claimants.
Launch polling reuses process snapshots and briefly caches launcher detection;
generated configuration scans share traversal and ownership claims across
enabled mods in a Library listing. Folder checks hash baseline files, not new
paths, and config-backup preview hashes only the selected candidate. Staging
repair tries verified external candidates before extracting an archive.
Unchanged deployments reuse the ownership observed at the pre-write safety
check; changed files and conflicts still check current ownership. Activity
history has separate filtered/unfiltered queries and scoped indexes for history
and rollback; catalog migration replaces the older profile-history index.
Catalog layout migration is cached per instance while still checking legacy
paths and pending recovery; discovery and website parsing reuse compiled
regexes. Config merge previews parse each input once, and archive fallback
configurations share a basename index.
Git links found on supported pages take precedence; GTA6Modding is update-only.
Platform metadata filters explicit Linux assets and Linux-only releases, while
runner names are parsed from release notes and descriptions as informational
evidence only. Unknown runner compatibility never blocks imports.
API-backed pages can link to another supported mod page (for example VISE to
GTA6Mods.site); Git discovery follows those links with cycle and depth limits.
GTA6-Mods.io exposes public catalog and detail APIs; it prefers external Git
releases when identified, otherwise its own hosted downloads are restricted to
its API and exact CDN host. Direct public downloads are validated by host and optional SHA-256; websites
that require sign-in or browser challenges surface a manual import fallback.
Dependency links such as VISE requirements are ignored when identifying a mod's
own Git repository. Dashboard update requests run concurrently.

Old-version cleanup is computed in the core from `version_files.size_bytes`.
It preserves the latest version and every version selected or enabled in any
profile, including inactive profiles, as well as versions that still own game
files. The UI uses the same usage and threshold for Dashboard warnings and
opt-in automatic cleanup; manual cleanup still asks for one confirmation.

## Storage

The catalog is `catalog.sqlite3` in the OS application-data folder. The staging
folder contains:

| Path | Contents |
| --- | --- |
| `<id>/<version>/payload/` | Read-only staged files |
| `<id>/<version>/source/` | Original archive |
| `<id>/<version>/moonpool.json` | Recoverable mod identity, sources, dependencies, exclusions, and file decisions |
| `backups/` | Preserved game files |
| `.modmanager/config-backups/` | Per-file configuration backups |
| `.modmanager/` | Downloads, import reviews, and trash |

`Catalog::connect` applies migrations in a transaction, after backing up the
database. To add one, create the SQL file in `core/migrations/`, apply it in
`Catalog::migrate`, and raise [`SCHEMA_VERSION`](../src-tauri/src/core/catalog.rs).
Error history is stored in `error_history`; explicit ownership precedence is in
`ownership_priority`. Database backups live beside the catalog; `backups/` in
the staging folder contains game originals.

When a staging folder is selected or Library is refreshed, Moonpool imports
untracked version folders automatically as staged entries; it never deploys
them. Per-version records preserve editable metadata; every catalog version
missing one is backfilled during the same sync. Older folders without records
use their payload and embedded metadata to infer destinations; missing source
paths are not guessed.
Recovery still enumerates staging roots and checks known sidecars; cached
version-directory listings expire after five seconds or when the directory
changes. The sync indexes known mod IDs and roots once and checks cached version
membership without nested scans. An explicit Library refresh forces a fresh scan.
Per-version dependency edits and missing-sidecar backfills update only the
affected version's record; global mod edits still refresh all versions.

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

`vmod.json` and `mod.json` are general metadata; `mods.json` is accepted for
scripts, native files, and mixed packages. `vise.mod.json` and explicit VISE
package schemas describe VISE packages regardless of filename.
The shallowest metadata file wins; when several exist, a deterministic priority
is used and warnings are shown instead of rejecting the import.
`vise.mod.json` also defines the `packages/<id>/` deployment layout. Linked
semantic Git tags take precedence over an archive's packaging suffix; the
comparison strips `-VISE` but preserves genuine prereleases such as `-rc2`.

`version_files.config_override` stores explicit configuration decisions per
version. `paths::config_for` applies overrides before automatic detection;
manual choices are reused by import decisions. Configuration detection includes
common config extensions and likely text names such as `rv_config.txt`, but
excludes manifests and documentation examples.

`Inspection.metadata` distinguishes absent fields from explicitly empty ones.
Updates preserve previous dependency and exclusion choices when metadata omits
them; bulk updates pause when declared metadata changes. Manifest destinations
and configuration file patterns are validated before inspection completes.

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
Disable recovery does not recreate files that were already missing. If a staged
file is missing while its managed game copy still exists, disable snapshots that
copy for rollback before removing it. Required backups are verified before
creating a disable journal; missing recorded paths are restored from identical
same-name copies in staging when available, without replacing mismatched files.

Critical mod operations also hold a shared `.critical.lock` beside the
catalog. Launch takes an exclusive lock, so it waits for no operation and
reports a clear error while any window is modifying mods. Shared locks allow
nested operations such as rollback, profile switching, and cleanup to call
deployment or removal without deadlocking. Read-only checks and planning do
not hold this lock. The frontend tracks mutation commands immediately; the
backend lock covers other processes and is refreshed on focus and periodically.

Configurations (`paths::config_for`) are always copied, never linked, and have
no ownership record. Ordinary deployment skips existing configurations, does not
verify them as managed files, and leaves them behind. Opt-in template transfer
can update them explicitly. `release_configs` separates configurations that
earlier versions linked.

Ownership records tie each game file to a staged file, its hash, and any backup.
Removing a mod moves its folder to trash before deleting its catalog entries, so
a failure can be undone.
ID edits keep the recorded physical staging path when deployed hard links may be
open; catalog IDs and references still change. New versions and folder actions
continue to use that path rather than assuming the current ID names the folder.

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

`tauri.conf.json` sets a content security policy that allows bundled assets and
Tauri IPC; images are allowed from explicitly listed providers. Inline styles
are allowed because Radix needs them. New remote content requires a policy
change.
