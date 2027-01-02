# Roadmap

[Active milestones](#active-milestones) ·
[Later milestones](#later-milestones) · [Completed](#completed)

## Active milestones

No active milestones.

### Further optimization candidates

| Priority | Opportunity | Why it matters |
| --- | --- | --- |
| High | [x] Reuse process and launcher observations for launch-status polling. | The app polls every three seconds; a configured target currently creates a fresh process snapshot each time, and auto-detection scans directories repeatedly. Preserve exact target matching and refresh on relevant changes. |
| High | [x] Share generated-configuration scan data across enabled mods. | Each enabled mod without known configs repeats the same game-root scans and catalog claim queries. Share safe traversal/claim data per call while keeping per-mod matching and exclusions intact. |
| Medium | [x] Hash only relevant folder-update files. | Folder checks hash new paths, but new-file detection only needs their names; known baseline files still need full hashes to catch same-size edits. Preserve safety, limits and symlink checks. |
| Medium | [x] Avoid hashing every config backup when previewing one. | Backup listing still hashes candidates for its API; preview/restore should only hash the selected backup again, preserving stale-backup detection. |
| Medium | [x] Make staging-repair archive fallback selective. | A reset can extract the whole original archive before checking any matching external candidate; consider matching required paths or trying verified local candidates first. Keep full-hash validation and no partial writes. |

These are code findings, not measured live-deployment gains. Benchmark
representative catalogs and game folders before prioritizing implementation.

### Remaining optimization candidates

| Priority | Opportunity | Why it matters |
| --- | --- | --- |
| High | [x] Reuse website/API data within a single Git fallback operation. | Git fallback and release inspection now share API responses or HTML per operation; a new operation starts fresh. |
| Medium | [x] Reuse prepared ownership data across the apply/disable operation. | Unchanged files reuse the ownership observed by the pre-write safety check during bookkeeping; ownership changes and filesystem hashes still use the existing checks. Disable already reads each ownership row once. |
| Medium | [x] Cache curated Git availability and README enrichment briefly per Discovery session. | Confirmed Git availability and meaningful README details are cached per catalog; transient failures and empty details are retried. |
| Medium | [x] Optimize history queries for large catalogs. | Activity uses separate filtered and unfiltered queries and indexes; rollback uses a scoped action index. Query plans are covered by tests. |

### Next optimization candidates

| Priority | Opportunity | Why it matters |
| --- | --- | --- |
| High | [x] Make catalog connection setup cheaper without weakening recovery. | Every `connect()` runs legacy-layout queries and a pending-journal lookup under a global mutex; separate one-time migration work from per-connection safety checks. |
| High | [x] Cache compiled regexes in discovery and web-source parsing. | Git README parsing and GTA6 Mods FR compile regexes repeatedly; the common HTML stripping helper also compiles one on each call. |
| Medium | [x] Parse config templates once for merge and new-setting previews. | Opening Mod settings computes a merge and a new-settings list separately; both parse the same INI/JSON text. |
| Medium | [x] Avoid repeated directory scans while resolving archive config fallbacks. | Each unmatched config file recursively scans the same extracted archive for its basename; build a safe basename index once per archive. |
| Medium | [x] Avoid duplicate file size metadata lookups in import collection. | `collect()` already obtains `symlink_metadata`; it calls `metadata` again for size. Keep symlink and file-type checks. |

## Later milestones

- [ ] Consider sandboxed, explicitly approved execution of third-party install scripts.

## Completed

See [CHANGELOG.md](CHANGELOG.md) for released and historical version notes.
This section keeps roadmap-only work, not a second copy of released features.

### Filesystem and diagnostics optimizations

- [x] Separated basic mod listing from configuration scans for diagnostics and
  mod-list operations; Library still performs configuration checks.
- [x] Hashed configuration text from the bytes already read and reused
  ownership data within deployment planning and verification.
- [x] Avoided rereading staged configuration defaults and reused archive
  extraction across files in an operation.
- [x] Limited dependency edits and missing-sidecar backfills to affected
  versions; dependency suggestions share candidate versions per diagnostics call.
- [x] Indexed known staging roots and mod IDs during recovery, and batched
  active-profile ownership priorities for Library diagnostics.

### Roadmap-only notes

- [x] Investigated additional sources: ModDB has GTA VI listings and public Git links;
  Nexus Mods has a community hub but returned 403 for direct mod-list access;
  GTA-6-Mods.org and GTA6-Mods.net advertised no installable PC mods.
- [x] Added GTA6-Mods.io as a distinct source with public catalog and download
  integration; explicitly selected GTA6 Mods FR failures are surfaced.
- [x] Prepared a 1024px logo and multi-resolution Windows icon, enlarged the
  sidebar mark, and validated the moon/horizon alignment.
- [x] Reviewed UI accessibility and safety, including navigation, search focus, modal
  feedback, narrow layouts, deployment conflicts, recovery journals, catalog backups,
  and download limits and cleanup.
- [x] Added keyboard-accessible Library scroll controls for overflowing columns and actions.
- [x] Expanded curated Git discovery with public repositories that have verified
  stable release archives.
- [x] Created the GitHub repository with an MIT license, protected `main`,
  issue and pull request templates, automated checks, and release automation.
