export function errorGuidance(source: string, message: string): string[] {
  const text = message.toLowerCase()
  if (text.includes("does not list a mod version")) return ["Open the mod page to check its version manually.", "If the mod has a Git repository, link it in Edit Mod to enable update checks."]
  if (text.includes("404 not found") && text.includes("http")) return ["Open the source URL and check that it still points to the mod page.", "If the page moved, update the source URL in Edit Mod and retry."]
  if (text.includes("unowned") || text.includes("already exists")) return ["Review the destination in the Library before replacing anything.", "Choose a backup or an explicit replacement if the existing file is yours."]
  if (text.includes("was edited") || text.includes("edited managed") || text.includes("managed file")) return ["Review deployed changes in the Library before retrying.", "Keep your edits if you need them; Moonpool retains the original backup."]
  if (text.includes("staged file") || text.includes("staging file")) return ["Open Versions → Review / reset staging to check the recorded hashes.", "Reset only from a matching known-good copy, or re-import a trusted version."]
  if (text.includes("staging folder") || text.includes("game folder") || text.includes("overlap")) return ["Check the folder paths in Settings and make sure they exist and are accessible.", "The game and staging folders must not contain each other."]
  if (text.includes("dependency") || text.includes("incompatible")) return ["Open Library → Review conflicts and dependencies.", "Edit the dependency ID or range, or stage a compatible version."]
  if (text.includes("github") || text.includes("gitlab") || text.includes("gitea") || text.includes("forgejo") || text.includes("codeberg") || text.includes("repository") || text.includes("release")) return ["Check the repository URL, release, and network connection.", "For private repositories, sign in through GitHub CLI or check the provider token."]
  if (text.includes("permission") || text.includes("access denied") || text.includes("filesystem") || text.includes("symbolic link")) return ["Check folder permissions and whether another program has locked the file.", "If using symbolic links, enable Windows Developer Mode or choose copies in Settings."]
  if (source === "Settings" || source === "Setup") return ["Check the selected paths and settings, then retry.", "Open the logs folder in Settings if the error persists."]
  return ["Retry the operation after checking its inputs and that any required files or folders are available.", "If it persists, open the logs folder in Settings and share the copied error details."]
}
