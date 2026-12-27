# Roadmap

## Active milestones

- [ ] Change "Review folder changes" to "Review source changes"
- [ ] Change "Review deployment changes" to "Review deployed changes"
- [ ] Add multiple rows when many status indicators are present (like 2 per row)
- [ ] Test the files in the `1.0.0` draft release, then publish it.

## Later milestones

- [ ] Implement deployment-profile design: allow multiple game instances and profiles for the same instance.

## Completed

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
