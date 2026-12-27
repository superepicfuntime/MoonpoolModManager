# Changelog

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
