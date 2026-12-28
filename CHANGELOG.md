# Changelog

## 1.1.0

- Check for Moonpool releases at startup or in Settings, verify the portable executable against the published SHA-256, and restart to install it. Users of 1.0.1 must download this version manually once to get the updater.
- Select Library mods with checkboxes, row clicks, or Shift-click ranges to deploy, enable, disable, update, or remove just those mods. Filter by updates, status, or issues beside sorting; open staged payloads or folder-mod sources from the Library.
- Deploy safe mods directly, keeping reviews for conflicts. Keep deployment status as the primary badge and other notices compact; allow staged-but-undeployed mods to be disabled.
- Clean GitHub repository links, including release pages and tracking queries. Ignore the `-VISE` packaging suffix when comparing versions, while preserving genuine prereleases such as `-rc2`.
- **Configuration files** are now separate copies that mods can save to. They are only deployed when missing, and are never overwritten, checked, or removed. Existing linked configurations are converted the next time a mod is deployed, enabled, or a deployed mod is disabled.
- **Update All** now stages every selected update instead of only the first.
- **Enable** no longer opens a review unless a file conflicts, and **Enable All** appears when no mods are enabled.
- **Deploy** a mod straight from the message shown after adding it.
- Detect the Tequila launcher.
- Accept quoted launcher paths and paths followed by arguments, and clear old errors in Settings once a change is saved.
- Recheck files, dependencies, and updates after every action, including failed ones.
- The default sort puts mods with any notice first, except disabled mods.

## 1.0.1

Dependency maintenance release; no user-facing behavior changes.

- Update TypeScript to 7.1.2, `@types/node` to 26.6.12, and `lucide-react` to 1.96.0.
- Update `sevenz-rust2` to 0.30.0, `sysinfo` to 0.38.4, `rusqlite` to 0.44.0, and `sha2` to 0.11.3.

## 1.0.0

First public release.

- **Import** mods from GitHub, GitLab, Gitea, Forgejo, and Codeberg releases, archives (`.zip`, `.vmod`, `.7z`, `.rar`), local folders, and standalone `.asi` or `.dll` files. You review every import before it is staged.
- **Deploy safely** with hard links, copies, or optional symbolic links. Moonpool asks before replacing files it does not own or that you edited, backs up originals, and rolls back if something fails.
- **Switch versions** at any time. Staged versions never change, so you can always go back.
- **Stay up to date** with release checks for linked repositories and change detection for local folders.
- **Handle dependencies** with warnings for missing or incompatible mods and a Deploy All that installs them in order.
- **Verify files** against recorded hashes, and restore changed staged files from a matching copy.
- **Install VISE**, the native mod loader, and launch the game from the app.
- **Back up** the catalog or share your mod configuration. Settings from earlier test builds are moved automatically.
