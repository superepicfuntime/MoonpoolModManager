# Settings and mod configuration

See the [documentation index](README.md) for other topics, or return to the
[project README](../README.md) for setup and downloads.

[Mod configuration](#mod-configuration) · [Settings](#settings) ·
[Private repositories](#private-repositories)

## Mod configuration

When several files are detected, select **Set as primary configuration** to
open that file initially. Select **Clear primary configuration** to return to
the default file order. The Library shows a **New configuration defaults**
badge when a deployed mod has new settings in a newer staged or
deployed version. Enable **Automatically merge new defaults on deployment**
in Mod settings to add them on deployment; this is opt-in per mod. Existing
values are carried into the new default template; its order, layout, and comments
are kept. INI/CFG settings absent from the template are preserved separately
and clearly marked. A backup is made before writing. You can also preview and
merge manually. Supported formats are INI/CFG text (including `.conf`,
`.config`, and detected `.txt`) and valid JSON. JSON carries values recursively
and retains the template's key order. TOML, YAML, and XML remain editable but
require manual merging.

Use **Mod settings** in the Library to edit detected configuration files for
the current version. The editor shows the deployed text or, before deployment,
the staged default when available. Deploy the mod first to save changes. A
default can be restored from a verified archive or staged copy; Moonpool asks
before replacing an existing game file and keeps a backup in staging. Common
configuration files are detected automatically; **Edit** can mark other files as
configuration. After deployment, newly generated game configuration is recognized
when its name or containing folder matches the mod ID, a deployed file's name
(for example, `Example.asi` matches both `Example.ini` and
`Example-settings.ini`), or a mod-specific folder used by a deployed file.
Generic folders such as `plugins/` are not enough on their own; a shared
folder alone is not enough to link a file, but a matching filename can still
identify it. A file claimed by another mod is not linked, including a
destination reserved by another staged version. VISE runtime data
under `scripts/.data/` and `bin/scripts/.data/` is never linked as mod
configuration. UTF-8 text up to 1 MB is supported. Syntax colors cover
INI/CFG, JSON, TOML, YAML, and XML; unknown
text stays plain. Editing is text-only. Library keeps **Mod settings** visible
but disabled when no configuration is detected.

For INI/CFG text and JSON files, **Merge new defaults** carries existing values
into the verified new template without mixing in old comments or layout. It asks
before writing and previews only new settings and their values; copied values and
layout changes are not highlighted. Choose **Use new defaults instead** to replace
your saved values outright, or keep the default **Keep my values** choice. A
backup is kept in either case. Save or discard unsaved edits first.
**Previous backups** shows earlier copies across versions and previews changes
before restoring one.

## Settings

- **Old staged versions** shows removable payload space across all mods and
  offers a single cleanup confirmation. The latest version and any version
  selected or enabled in a profile are kept, along with versions that still
  own game files. Dashboard warns when removable versions use at least 1 GB,
  or at least 100 MB and 50% of staged space. Automatic cleanup at the same
  threshold is optional and off by default.
- **Run Setup Wizard** is beside **Save Folders** if you want to review your
  folder setup again.
- Failed Settings and **Edit Mod** saves offer **Revert** to restore the last
  saved values without undoing successful operations.
- **Launch Game** detects LARP, Vodka, and Tequila launchers near the game
  folder, or uses an executable or Steam URL that you choose. An open launcher
  does not mark the game as running; Moonpool checks its corresponding runner.
  The button locks immediately after you choose it. After a successful launch
  request it waits 10 seconds before checking whether the game opened; if it
  is not detected, the button unlocks for retry. A launch failure unlocks
  immediately.
  Launch is blocked while mod operations are in progress, including deployment,
  rollback, staging updates, profile switching, and configuration changes. This
  also applies to operations from another Moonpool window. It warns before
  launching when mods are staged but not deployed; you can cancel or launch
  anyway.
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
- **Edit Mod** and Settings group related controls into labeled sections. Success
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

Moonpool supports one game (GTA VI) and multiple deployment profiles; only one
profile is active at a time. Once mods exist, the staging folder cannot be moved
in Settings. To change the game folder, disable managed mods first.

### Private repositories

Sign in to GitHub from Settings using the GitHub CLI (`gh`), or set
`GITHUB_TOKEN` or `GH_TOKEN`. Other providers use `GITLAB_TOKEN`,
`GITEA_TOKEN`, `FORGEJO_TOKEN`, or `CODEBERG_TOKEN` (for Codeberg).
Self-hosted servers need a host-specific name, such as
`GITLAB_TOKEN_GIT_EXAMPLE_COM`; the host is uppercased and punctuation becomes
an underscore. Do not put tokens into repository URLs.
