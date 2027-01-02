# Mod management

See the [documentation index](README.md) for other topics, or return to the
[project README](../README.md) for setup and downloads.

[Adding mods](#adding-mods) · [Mod metadata](#mod-metadata) ·
[Deploying](#deploying) · [Keeping mods healthy](#keeping-mods-healthy)

## Adding mods

The experimental **Discovery** page searches VISE, GTA6Mods, GTA6 Mods FR,
GTA6-Mods.io, and known public Git repositories. It can prefill a result in
**Add Mod**. Matching website and Git listings are grouped; installed mods are identified. Filter by
source or category, sort by popularity, date, or installed update status when
available, and use the page controls to see more results. Enable **Hide
Installed** to omit mods already in your catalog, including staged, deployed,
and disabled mods. It filters the current page; pagination remains available
when that page contains only installed mods.

Discovery loads default results on your first visit each session. Search with
an empty query to reload them, or select a source to narrow them. Clear buttons
reset searches and filters and return focus so you can continue typing or choosing.
Changing pages clears old results while the next page loads. A shield beside a
listing's source means a source confirms compatibility with your configured
runner; hover or focus it for details. Unconfirmed or unlisted compatibility is
not shown. VISE and ViceHook requirements are omitted because VISE includes
ViceHook compatibility; other listed requirements remain visible.
Results are paired for the default two-column layout when more are available;
an unmatched final result leaves an empty slot instead of duplicating a listing.
Curated Git
results are manually selected public repositories and use repository previews.
Repositories that return not found or gone are hidden automatically; temporary
network or GitHub errors do not hide results. They are not endorsements or affiliations.
The curated list includes SuperEpicFuntime's public GTA VI mods. Where a Windows
VISE fork exists, it is preferred over a Linux/PengVIn-only original; explicitly
Linux/PengVIn-only projects are excluded. Projects in development may not yet
have a stable release.
GTA6 Mods FR navigation and legal pages are excluded. Its thumbnails and
descriptions appear when its public pages are accessible; Discovery uses taller
previews across window sizes. If it blocks requests,
results from the other sources remain usable.
GTA6-Mods.io lists public mods and supports hosted downloads or linked Git releases.

Moonpool does not endorse or guarantee the authenticity or safety of any
third-party mod or source. You are responsible for verifying both independently
before downloading or installing a mod. Check the publisher, official project
or source, and file details; use a trusted malware scanner where appropriate.
Supporting a website or checking a release does not mean Moonpool has vetted it.

| Source | Details |
| --- | --- |
| Git release | GitHub, GitLab, Gitea, Forgejo, and Codeberg, including self-hosted servers |
| Mod website | VISE, GTA6Modding (update checks only), GTA6 Mods FR, LibertyCity, GTA6Mods.site, and GTA6-Mods.io |
| Archive | `.zip`, `.vmod`, `.7z`, and `.rar` |
| Local folder | Watched for changes after import |
| Standalone file | `.asi` or `.dll` |

- Imports are limited to 2 GB uncompressed and 10,000 entries. Links, path
  traversal, encrypted archives, and multipart RAR files are rejected.
- Known folders such as `plugins/` and `scripts/` are mapped automatically.
  Generic `.dll` suggestions use `mods/`; `.asi` suggestions use `plugins/`.
  Explicit folder layouts and manifest destinations are preserved.
  Files under `addon-packs/` or `mods/addon-packs/` default to
  `mods/addon-packs/`, including when the archive wraps that folder.
  A root `.asi`, `.luau`, or `.lua` also identifies companion files: sibling
  paths retain their layout under `plugins/` or `scripts/`, so
  `helpme/answer.opus` maps to `scripts/helpme/answer.opus` beside `helpme.luau`.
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
- Existing staging folders are automatically imported when you select the
  staging folder or refresh Library. Moonpool keeps a `moonpool.json` record
  beside each version's payload to preserve its identity, sources, dependencies,
  exclusions, and file decisions. Older versions without a record are inferred
  from their payload and metadata; missing external folder sources are left blank.
  Recovered versions are staged, not deployed.
- **Add Mod** and **Edit Mod** warn when another mod uses the ID, ignoring
  case. A case-only change to the mod you are editing is allowed.
- Renaming an enabled hard-linked mod changes its ID without moving open staged
  files. The existing staging folder remains usable for future versions.
- Archive filenames can infer an identity and version from either dotted or
  hyphenated versions: `Adrenaline-Plus-0-1-2.zip` becomes `Adrenaline Plus`,
  ID `adrenaline-plus`, version `0.1.2`. Metadata takes precedence.
- Git repository links can include a releases page or tracking query; Moonpool
  cleans them to the repository. A linked semantic release tag takes precedence
  over packaging suffixes such as `-VISE`; prereleases such as `-rc2` are kept.
- Archive and standalone imports can save an optional manual source URL for
  later reference. For supported websites, Moonpool checks the latest version
  and prefers a linked Git repository when available. It follows redirects and
  links between supported websites to find the original source. VISE descriptions
  are also searched for a public Git repository when no source URL is provided.
  Known Git URLs entered as a manual source are linked automatically.
  Rate limits, browser challenges, and sources without a published version stay
  quiet during automatic checks; explicit checks still show their details.
  If that repository has no usable releases, Moonpool falls back to the website.
- Public downloads are supported. If a site requires a browser challenge or
  sign-in, download there and import the archive yourself. If a page does not
  publish a mod version, check it manually or link a Git repository. For
  LibertyCity, Moonpool infers a version from the filename when possible;
  otherwise enter it during import review. Unsupported checks stay marked in
  Library without generating repeated errors. GTA6Modding is update-check only.
- Linux-only releases and assets are filtered from automatic selection.
  Runner compatibility is informational: Moonpool shows when a source explicitly
  lists your runner, but does not block mods when compatibility is unknown.
- **Check All** in Library checks all eligible mod sources and folders, plus
  Moonpool updates, including disabled mods. When mods are selected, it checks the selection. The
  Dashboard's **Check** also checks supported manual mod websites and VISE;
  checks run concurrently. Updates for disabled mods are shown and can be staged
  without enabling or deploying them.
- Repository downloads are deleted once staged, because the version keeps its
  own copy of the archive. Abandoned downloads and import reviews are removed at
  startup after seven days.
- Drag one archive, folder, `.asi`, or `.dll` onto **Add Mod** or the
  **Library** to open the normal import review. The picker remains available.
- If you download a checked mod yourself, choose **Import downloaded file** in
  Add Mod or in Library release review. It appears below the release assets;
  **Download & Review** remains the default action on the right. Moonpool
  matches the checked source to an existing Library mod and reuses its ID,
  earlier file decisions, and dependencies. Manual imports also recognize
  case-insensitive IDs and unique matching display names to avoid duplicate
  entries.

### Mod metadata

Use `vmod.json` at the archive root for a standard mod. `mod.json` is also
recognized. `mods.json` is accepted for scripts, native files, and mixed
packages; explicit VISE package schemas are recognized even in `mods.json`.
If metadata is malformed, ambiguous, or uses an unexpected format, Moonpool
warns and continues with safe inferred values and manual review.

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
`mods.json` can describe a single mod or a `mods` list. Entries are matched to
runtime filenames or explicit IDs; if several entries match, Moonpool warns
and leaves the identity for review instead of guessing.

## Deploying

Compatibility files can supply optional asset choices and declarative file rules.
Built-in rules are bundled with Moonpool; custom rules can be imported in
Settings or added manually to AppData `moonpoolmodmanager/compat`. Optional
dependencies are retained but do not produce missing-dependency warnings.
Third-party install scripts are not executed.
The bundled Epilogue VI rule offers its optional Extended Home Life plugin and
excludes release documentation and images from deployment.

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
  they are yours: Moonpool does not replace existing values or remove them
  during ordinary deployment. With automatic merging enabled, it carries
  existing values into the new verified template and keeps a backup. You can
  also merge manually in **Mod settings**; Library flags new settings.
  Older linked configurations are converted to independent copies the next time
  a mod is deployed, enabled, or a deployed mod is disabled.
- Moonpool detects common configuration extensions and names such as
  `rv_config.txt`. Use **Config** in import review or mod editing to mark any
  other file, or to opt out of automatic detection. Manual choices are reused
  for updates; manifests cannot be marked as configuration.
- If an operation fails or the app closes partway through, its changes are
  rolled back.
- **Deploy All** deploys dependencies first and retries only what failed.
  Missing or incompatible dependencies warn but do not block. The bulk dialog
  lets you choose staged mods and resolve conflicts individually.
- **Versions** deploys or removes a staged version. **Disable** removes a
  mod's files but keeps its staged versions; it can also disable a staged mod
  that has never been deployed. Managed files already missing from the game
  are not recreated if a disable operation needs to roll back. If a backup is
  missing, Moonpool first looks for an identical copy in staging. If none exists,
  it reports the affected destination before changing any game files. **Enable**
  puts them back, and asks only if a file conflicts.
- **Clean up old versions** removes eligible staged versions in one operation
  and reports any it could not remove. It keeps the latest version and versions
  selected or enabled in any profile, along with versions that still own game
  files; a mod always keeps at least one version.
  The Versions dialog shows each staged payload's size and the total available
  for removal.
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
  compact icons; hover over or keyboard-focus an icon to see its label and
  details. The default sort puts mods with notices first, except disabled mods.
- Use **Review conflicts and dependencies** beside the Library mod count to see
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
  Dashboard check errors. The Library also marks failed checks on the mod row;
  Library bulk checks and updates show failures without adding them to Activity
  Errors. Manual mod update checks also check for a new Moonpool release.
- The Dashboard **Library Snapshot** lists recently changed mods rather than
  alphabetical order. Activity names each mod for staging, deployment, disabling,
  rollback, and removal; when a mod has been removed, its ID is retained.
- Confirmations use silent, Moonpool-styled dialogs. Cancel is focused by
  default; Escape cancels, and focus returns to the action that opened it.
- Folder updates append the next unused iterator when the manifest repeats
  the staged version (`1.0.0-1`, `1.0.0-2`), without incrementing the base
  version. A different explicit manifest version is preserved. Known
  folder changes can be staged and deployed without opening manual review;
  new files or removed runtime files still need a decision.
- **Update All** stages the updates you select, reusing each mod's destinations
  and exclusions, including folder changes and native Git release assets
  (`.asi` and `.dll`) alongside archives. Updates that need a decision,
  including changed manifest dependencies or exclusions, are left for you to
  review. When metadata is absent, earlier dependency and exclusion choices
  are retained.
- Individual updates with only existing files also stage directly when earlier
  choices are available; new runtime files or changed metadata still open review.
- A single supported release asset is used directly. If a release has several
  assets, an explicit choice is remembered across versions; use **Edit** →
  **Review releases** to choose another asset.
- Updates to already deployed mods are applied automatically when safe. New
  files or changed metadata may still need review; conflicts remain staged for
  manual resolution. Previously disabled mods remain disabled after updating;
  new mods that were not deployed stay staged.
- **Versions → Roll back to previous** and **Settings → Profiles → Roll back
  profile** restore previous successfully deployed versions when safe. Conflicts
  are reported without overwriting files. Launch warns about deployed dependency
  and ownership issues.
- **Settings → Shareable Mod List** exports IDs, versions, and public sources
  without third-party files or local paths. Importing compares the list with your
  catalog and does not download or deploy anything.

Dependencies can be entered with separate minimum and maximum versions.
`min_vise_version` and `max_vise_version` in mod metadata become inclusive
minimum and maximum dependencies for `vise`.
