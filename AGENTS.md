# Moonpool contributor guide

- Keep core operations in `src-tauri/src/core` independent of Tauri; commands
  should adapt typed inputs and outputs while the React UI displays errors.
- Keep staged versions immutable after import.
- Prefer hard links only after confirming staging and game paths share a volume;
  otherwise copy. Symbolic links must be explicitly selected.
- Never overwrite an unowned destination or edited managed file without an
  explicit conflict resolution.
- Validate archive paths, mod IDs, versions, dependency ranges, ownership, and
  conflicts before writing to the game directory.
- Keep Rust core tests in temporary staging and game folders, never real game
  data.
- Use the shared shadcn components in `src/components/ui` and preserve keyboard
  and screen-reader behavior.
- Update `README.md` for user-visible behavior, `DEVELOPMENT.md` for
  architecture, `TODO.md` for approved roadmap changes, and `CHANGELOG.md` for
  release changes.
- Do not add Copilot as a commit co-author or contributor. Use human author
  attribution.
