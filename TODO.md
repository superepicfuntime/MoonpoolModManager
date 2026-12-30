# Roadmap

## Active milestones/issues

- [x] Test a mod discovery page that retrieves mods from various sources.
  - Experimental: VISE and GTA6Mods are available; no results are vetted.
  - [x] Add sorting and filtering options
    - Filtering by source, category, and compatibility
    - Sorting by popularity, date added, and update status
    - Possibly combine multiple filters for more precise results
  - [x] Add support for more sources (from already compatible sites)
  - [x] Ensure consistent scaling between items (add empty rows where necessary and appropriate)
  - [x] Improve user interface for mod discovery results (e.g., thumbnails, previews, and detailed information)
  - [x] Change wording for "Open source" button, it should clearly indicate the action it performs (e.g., "View source" or "Open in browser")
  - [x] Remove game compatibility version (cv) from the mod discovery results, it's not relevant for external reasons
  - [x] Try to combine categories from different sources for a unified filtering experience
  - [x] Choose a different default sorting option that is provided by all sources
    - Name doesn't make sense as a default sorting option
  - [x] Consider options for "GTA6 Mods FR: Git source request failed: HTTP status client error (403 Forbidden) for url (https://gta6-mods.fr/en/?s=mod)"
    - Investigate why the request is failing and consider implementing a workaround or alternative approach
    - Otherwise, remove or disable the source to prevent repeated errors
       - Only for discovery purposes, not for actual mod deployment
  - [x] Rename "Discover Mods" to "Discovery" to match length of other section titles better
  - [x] Add another source that is a list of known mod repositories
    - Make the list using my live data and a quick search for others
  - [x] Attempt to detect when a mod is already present in the user's setup to avoid duplicate deployments
  - [x] Attempt to detect and handle when a mod is available from multiple sources
- [x] When linking to specific settings, make sure the link correctly navigates to the intended section within the settings page
- [x] Instead of linking to settings with the dashboard's old versions notice, start the action directly within the dashboard
  - In general, avoid unnecessary navigation steps and ensure actions are as direct and intuitive as possible
- [x] Limit the amount of data retrieved and displayed for mod discovery results to improve performance and usability
  - Consider implementing pagination or lazy loading to manage large sets of discovery results
- [x] For our "curated" list of mod repositories, select images and descriptions that best represent each repository to improve visual appeal and user understanding
  - DO NOT IMPLY endorsement or official affiliation with the mod repositories listed
- [x] Remove the (incorrect) update available notice for mods in the discovery results
  - Just treat the discovery results as informational and do not display an update notice for mods that are already deployed
  - Consider adding a visual indicator to show which mods are already staged or deployed to avoid confusion
- [x] Some of our "curated" mod repositories have more appropriate images or descriptions that could be used to better represent them
  - A single sentence describing the repository's purpose or content is not sufficient if it does not accurately convey what the mod offers
- [x] Don't allow starting manually starting deployment of a mod that is already being deployed (like when automatically deploying after an update)

## Later milestones

- [ ] Add mod settings page for configuring individual mod options
  - Automatically detected based on mod metadata and available configuration options
  - Decide whether simply incorporating a text editor is sufficient for editing mod options or if a more structured UI is appropriate
  - Add option to revert individual mod settings to their default values
    - Possibly compare to source archive to ensure default values are accurately restored

## Completed

### 1.6.0

- [x] Added experimental Discovery with multiple sources, curated repositories, filters, sorting, pagination, and staged/deployed indicators.
- [x] Fixed Settings section navigation, direct Dashboard cleanup, and duplicate deployment protection.

### 1.5.2

- [x] Skipped update review for existing files when earlier choices could be reused; kept new runtime files and changed metadata under review.
- [x] Added Settings cleanup, Dashboard usage alerts, and opt-in automatic cleanup; preserved latest and profile-selected or enabled versions.
- [x] Automatically deployed safe updates to previously deployed mods and reflected the outcome in notifications; conflicts remain staged for review.

### 1.5.1

- [x] Grouped profiles by runner executable as well as game folder, allowing multiple profiles for the same runner with safe switching and preserved launch arguments.

### 1.5.0

- [x] Added deployment profiles for separate game folders and multiple selections for the same runner, with confirmed switching and shared staged versions.

### 1.4.4

- [x] Expanded portable mod configuration backups to include sources, dependencies, deployment status, file destinations and overrides, and conflict choices; restored matching staged mods without deploying or modifying game files.
- [x] Reported missing mods, versions, and files, plus manual deployment actions needed to match a backup.

### 1.4.3

- [x] Blocked game launch while mods are actively being deployed, including across Moonpool instances.
- [x] Detected the matching Tequila, Vodka, or LARP runner instead of treating an open launcher as a running game.
- [x] Investigated additional mod sources: ModDB has GTA VI listings and public Git links, so it is a candidate for Git-backed updates; Nexus Mods showed zero GTA VI results and returned 403 on direct access; GTA-6-Mods.org and GTA6-Mods.net advertised no installable PC mods.

### 1.4.2

- [x] Preferred linked Git repositories on VISE and other supported mod sites, including redirects; used Git releases for initial imports and updates when available and kept website fallback.
- [x] Added GTA6Mods.site as a mod source, including public downloads.
- [x] Added Back and Forward navigation and browser shortcuts.
- [x] Mapped ASI plugins and their assets under `mods/` to `plugins/`, preserving original layouts when a package also contains DLLs.
- [x] Showed payload size for each staged version and total removable old-version usage.

### 1.4.1

- [x] Warned before launching with undeployed mods.
- [x] Kept LibertyCity update checks active, inferred filename versions, and allowed manual versions when absent.
- [x] Fixed false VISE updates and dependency-link detection for GTA6 Mods FR.
- [x] Suppressed duplicate folder-update ID warnings and redundant single-asset selection.
- [x] Ran Dashboard checks concurrently, included manual sources, and added VISE package dependencies.
- [x] Added non-blocking third-party authenticity and safety guidance.

### 1.4.0 (unreleased)

- [x] Added per-file and grouped mod conflict resolution, including a winner for all files in a group and individual overrides.
- [x] Restored the previous owner when safe after the overriding mod is disabled or removed; hid resolved warnings while keeping them editable under diagnostics.
- [x] Warned immediately in Add Mod and Edit Mod when another mod already uses the ID.
- [x] Added optional manual source URLs during archive and standalone imports.
- [x] Added update checks for VISE, GTA6Modding (checks only), GTA6 Mods FR, and LibertyCity; preferred linked Git repositories.
- [x] Renamed Library's check action to **Check All** and included eligible sources and folder mods.
- [x] Kept minor errors in notifications and Activity without flagging the sidebar; combined repeated errors across views and restarts.
- [x] Excluded installation scripts and common documentation by default while preserving explicit overrides and asset files.

Includes the unpublished 1.3.1 changes.

### 1.3.0

- [x] Standardized the portable download as `Moonpool.exe` and retained update backups until the replacement launches successfully.
- [x] Moved the latest update check into Dashboard Updates and shortened its timestamp.
- [x] Incremented duplicate folder versions without reusing staged patches.
- [x] Parsed VISE minimum and maximum versions as dependencies.
- [x] Staged explicitly requested VISE updates without review when the Windows asset is known; remembered manual asset overrides.
- [x] Considered automatic deployment for modified-only updates; kept manual review and deployment for all mods.

### 1.2.0

- [x] Added Moonpool checks to manual mod update checks.
- [x] Re-read update metadata and preserved earlier choices when metadata is absent.
- [x] Added separate minimum and maximum dependency fields.
- [x] Organized Edit Mod and Settings with labeled sections.
- [x] Added bulk old-version removal with one confirmation; retained the selected and any enabled versions.
- [x] Added timed dismissal for success messages and a dedicated, persistent Activity Errors panel; errors stay visible until dismissed or a retry succeeds.
- [x] Hid empty error history, expanded errors with possible fixes, and flagged new errors in the sidebar.
- [x] Moved temporary feedback into overlays and used straight separators for section headers.
- [x] Removed the combined Settings header, added a separate Launch section, and hid the Add Mod identity callout while Git release assets are shown.
- [x] Moved Run Setup Wizard immediately before Save Folders in Settings.
- [x] Kept empty error history visible, added Revert for failed Settings and Edit Mod saves, and placed global notifications above Launch Game.
- [x] Limited sidebar feedback to two notifications, summarized long messages, and kept full errors accessible through Details and expandable Activity history.

### 1.1.2

Includes the unpublished 1.1.1 changes.

- [x] Added proactive Library diagnostics for overlapping destinations and resolution guidance.
- [x] Added compatible staged-version suggestions and explicit dependency-ID matching for mod metadata.
- [x] Added copyable errors, access to logs, per-repository update check status, and drag-and-drop imports.
- [x] Added automatic configuration detection and manual per-file overrides.

### 1.1.0

- [x] Completed final testing and published version `1.1.0`.
- [x] Made configuration files independent copies that are only deployed when missing and stay after removal.
- [x] Fixed Update All, launcher path errors, and stale mod status after actions; added Tequila detection.
- [x] Added Enable All and Deploy after adding a mod, removed the review when enabling, and sorted mods with notices first.
- [x] Added automatic Moonpool update checks and verified portable upgrades from Settings.
- [x] Added Library selection checkboxes and scoped bulk actions.
- [x] Added Library filters and actions to open staged and source folders.
- [x] Added compact status indicators, row and Shift-click selection, and direct deployment for safe plans.
- [x] Cleaned GitHub links and fixed `-VISE` packaging suffixes being mistaken for mod updates.
- [x] Kept deployment status primary, moved filters beside sorting, and allowed disabling staged-but-undeployed mods.

### 1.0.1

- [x] Merged the first Dependabot updates and released `1.0.1`.

### 1.0.0 and earlier

- [x] Built the Tauri/React/Rust app and approved UI shell; added tests, documentation, and version `1.0.0`.
- [x] Implemented SQLite-backed imports, staging, deployment, rollback, removal, recovery, and safe migration.
- [x] Added Git authentication and release updates, VISE support, dependencies/exclusions, and preserved originals.
- [x] Added game launching with running-instance detection, Library sorting, portable configuration, individual version removal, and opt-in symbolic links with filesystem error reporting.
- [x] Added manual source links for archive and standalone mods, and bulk Library actions for deployment and disabling.
- [x] Refined navigation, dialogs, notifications, scrollbars, and import/deployment workflows; compacted Activity and synchronized update state.
- [x] Added Library editing, aligned icon actions, and deployed-file verification.
- [x] Added 7z/RAR imports, database-only catalog backups and restore, and guided conflict resolution.
- [x] Applied Moonpool branding and folder-mod update tracking; refined import identity, deployment settings, and file review/reset workflows.
- [x] Increased Moonpool icon resolution across the application and validated the updated logo.
  - [x] Prepared a 1024px public asset and multi-resolution Windows icon; enlarged the sidebar mark.
  - [x] Aligned the bottom of the moon with the bottom edge of the upper horizon line and obtained user validation.
- [x] Reviewed UI/UX usability and accessibility, including navigation, search focus, modal recovery feedback, and narrow-window layouts.
- [x] Reviewed code safety and regressions across deployment ownership and conflicts, recovery journaling, catalog migration backups, and download size checks and cleanup.
- [x] Added visible, keyboard-accessible Library scroll controls when columns and mod actions exceed the available width.
- [x] Moved settings, logs, and preferences from `app.modmanager.desktop` to `moonpoolmodmanager`, with automatic migration of existing data.
- [x] Created the GitHub repository with an MIT license, protected `main`, issue and pull request templates, automated checks, and a release workflow.
- [x] Clarified the Library review labels and wrapped status indicators two per row.
- [x] Released version `1.0.0` as a portable app.
