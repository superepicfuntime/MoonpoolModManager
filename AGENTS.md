# Moonpool contributor guide

## Workflow

See [DEVELOPMENT.md](DEVELOPMENT.md) for commands, tests, and release
procedures; see the [documentation index](docs/README.md) for user and
architecture guides.

## Project rules

Keep the existing project and language conventions unless a change is explicitly
requested: TypeScript and React files use lowercase kebab-case where
applicable, React components use PascalCase, Rust modules use snake_case, and
migrations keep their numbered filenames. Do not rename existing files solely
to match a general naming preference.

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
  contributor workflow and architecture entry points, `TODO.md` for approved
  roadmap changes, and `CHANGELOG.md` for release changes. Put exhaustive user
  guidance in `docs/mods.md` or `docs/settings.md`, and implementation details
  in `docs/architecture.md`; keep entry-point documents linked to those topics.
- Do not add Copilot as a commit co-author or contributor. Use human author
  attribution.
