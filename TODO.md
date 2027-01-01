# Roadmap

[Active milestones](#active-milestonesissues) ·
[Later milestones](#later-milestones) · [Completed](#completed)

## Active milestones/issues

No active milestones.

## Later milestones

No later milestones.

## Completed

See [CHANGELOG.md](CHANGELOG.md) for released and historical version notes.
Keep recent unpublished work and roadmap-only items here; do not repeat
released changelog entries.

### 1.7.7

- [x] Highlighted only new configuration settings and values; added an explicit, backed-up
  option to replace saved values with new defaults.

### 1.7.6

- [x] Integrated manually downloaded checked mods with existing Library entries and dependencies,
  including case-insensitive IDs and unique display-name matching to avoid duplicates.
- [x] Parses hyphenated versions and preserves names and IDs for "Adrenaline-Plus-0-1-2.zip", "Trunk-Plus-0-1-1.zip", and "Zombix-Plus-0-1-2.zip".

### 1.7.5

- [x] Excluded VISE runtime data from mod configuration discovery and overrides.

### 1.7.4

- [x] Returned to Library after successful adds and profile rollbacks; Library actions
  remain in Library. Success feedback survives the navigation.
- [x] Added per-mod primary configuration selection for Mod settings.
- [x] Added opt-in automatic merging of new configuration defaults and comments,
  preserving existing values and keeping backups. INI/CFG text and JSON are
  supported; the Library flags available defaults.

### 1.7.2

- [x] Added configuration diff previews and per-file backup browsing and restore across versions.
- [x] Added mod and profile rollback to previous successfully deployed versions; conflicts
  remain explicit.
- [x] Added launch preflight warnings for deployed dependency and ownership issues.
- [x] Added shareable mod lists with IDs, versions, and public sources, without downloading
  or deploying files.
- [x] Added a Discovery search clear button that resets to default results.
- [x] Added clear controls to Library and Activity filters and prevented stale folder-change
  badges after version updates.

### 1.7.1

- [x] Added explicit, additive INI/CFG merging for missing settings and comments while
  preserving user values and backing up existing files.
- [x] Prevented Fair Races from matching FairRacesAuto and filtered GTA6 Mods FR navigation
  and legal pages from discovery.
- [x] Changed folder auto-incrementing to append a suffix iterator without changing the base
  semantic version.

### Roadmap-only notes

- [x] Investigated additional mod sources: ModDB has GTA VI listings and public Git links, so
  it is a candidate for Git-backed updates; Nexus Mods showed zero GTA VI results and returned
  403 on direct access; GTA-6-Mods.org and GTA6-Mods.net advertised no installable PC mods.
- [x] Increased Moonpool icon resolution across the application and validated the updated logo.
  - [x] Prepared a 1024px public asset and multi-resolution Windows icon; enlarged the sidebar mark.
  - [x] Aligned the bottom of the moon with the bottom edge of the upper horizon line and
    obtained user validation.
- [x] Reviewed UI/UX usability and accessibility, including navigation, search focus, modal
  recovery feedback, and narrow-window layouts.
- [x] Reviewed code safety and regressions across deployment ownership and conflicts,
  recovery journaling, catalog migration backups, and download size checks and cleanup.
- [x] Added visible, keyboard-accessible Library scroll controls when columns and mod actions
  exceed the available width.
- [x] Created the GitHub repository with an MIT license, protected `main`, issue and pull
  request templates, automated checks, and a release workflow.
