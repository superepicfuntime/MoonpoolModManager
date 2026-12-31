# Mod management

See the [documentation index](README.md) for other topics, or return to the
[project README](../README.md) for setup and downloads.

[Adding mods](#adding-mods) · [Mod metadata](#mod-metadata) ·
[Deploying](#deploying) · [Keeping mods healthy](#keeping-mods-healthy)

## Adding mods

The experimental **Discovery** page searches VISE, GTA6Mods, and GTA6 Mods FR
and can prefill a result in **Add Mod**. Results are not vetted; verify the
publisher and mod independently before installing. Filter by source or unified
category and sort by popularity, date, or installed update status when available.
Known public Git repositories are included as an additional source; matching
website and Git listings are grouped, and installed mods are identified.
Discovery loads default results on your first visit each session. Search with
an empty query to reload them, or select a source to narrow the results.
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
- **Add Mod** and **Edit Mod** warn immediately when another mod already uses the
  entered ID, ignoring case. A case-only change to the mod you are editing is
  allowed.
- Archive filenames can infer an identity and version from either dotted or
  hyphenated versions: `Adrenaline-Plus-0-1-2.zip` becomes `Adrenaline Plus`,
  ID `adrenaline-plus`, version `0.1.2`. Metadata takes precedence.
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
- If you download a checked mod yourself, choose **Import downloaded file** in
  Add Mod or in Library release review. Moonpool matches the checked source to
  an existing Library mod and reuses its ID, earlier file decisions, and
  dependencies. Manual archive imports also recognize case-insensitive IDs
  and unique matching display names so they do not create duplicate entries.

### Mod metadata

Use `vmod.json` at the archive root for a standard mod. `mod.json` is also
recognized. `mods.json` is supported for script-only mods; it is not a
universal or preferred format. Keep only one metadata file at the same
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
Script-only `mods.json` can describe a single mod or a `mods` list. Entries
are matched to script filenames or explicit IDs; a package with several
matching entries asks you to choose the intended entry instead of guessing.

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
  they are yours: Moonpool never replaces existing values or removes them.
  With automatic merging enabled for a mod, deployment adds only missing
  options and comments from verified defaults and keeps a backup. You can
  also merge manually in **Mod settings**; the Library flags new defaults.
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
  compact icons; hover over or keyboard-focus an icon to see its label and
  details. The default sort puts mods with notices first, except disabled mods.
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
  manual resolution. Mods that were not deployed stay staged.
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
