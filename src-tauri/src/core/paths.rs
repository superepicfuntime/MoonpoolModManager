use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

use super::error::CoreError;

static HYPHENATED_VERSION: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"(?i)(?:^|[-_ ])v?(\d{1,3})[-_](\d{1,3})[-_](\d{1,3})([-+][a-z][0-9a-z.-]*)?(?:$|[-_.])",
    )
    .unwrap()
});

pub fn without_package_suffix(value: &str) -> &str {
    value
        .get(value.len().saturating_sub(5)..)
        .filter(|suffix| suffix.eq_ignore_ascii_case("-VISE"))
        .map(|_| &value[..value.len() - 5])
        .unwrap_or(value)
}

pub(super) fn hyphenated_filename_version(stem: &str) -> Option<(std::ops::Range<usize>, String)> {
    let capture = HYPHENATED_VERSION.captures(stem)?;
    let end = capture.get(4).or_else(|| capture.get(3))?.end();
    let suffix = capture.get(4).map_or("", |value| value.as_str());
    let version = format!(
        "{}.{}.{}{}",
        &capture[1],
        &capture[2],
        &capture[3],
        without_package_suffix(suffix)
    );
    Some((capture.get(0)?.start()..end, version))
}

pub(super) fn mod_name_key(value: &str) -> String {
    value
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

pub(super) fn distinct_mod_extension(left: &str, right: &str) -> bool {
    let left = mod_name_key(left);
    let right = mod_name_key(right);
    if left.is_empty() || right.is_empty() || left == right {
        return false;
    }
    let variants = |value: &str| {
        [
            value.to_owned(),
            value.trim_start_matches("gta6").to_owned(),
            value.trim_start_matches("gtavi").to_owned(),
        ]
    };
    let suffix = |value: &str| {
        [
            "auto",
            "addon",
            "extension",
            "companion",
            "helper",
            "extra",
            "plus",
            "patch",
            "expanded",
            "lite",
            "pro",
            "advanced",
            "ultimate",
        ]
        .contains(&value)
    };
    for left in variants(&left) {
        for right in variants(&right) {
            if left.len() >= 4
                && right.len() >= 4
                && (left.strip_prefix(&right).is_some_and(suffix)
                    || right.strip_prefix(&left).is_some_and(suffix))
            {
                return true;
            }
        }
    }
    false
}

pub fn relative(value: &str) -> Result<PathBuf, CoreError> {
    let value = value.replace('\\', "/");
    if value.is_empty() || value.starts_with('/') || value.contains(':') || value.contains('\0') {
        return Err(CoreError::InvalidImport(format!(
            "unsafe relative path: {value}"
        )));
    }
    let mut output = PathBuf::new();
    for part in value.split('/') {
        if part == "." || part.is_empty() {
            continue;
        }
        if part == ".."
            || part.ends_with(['.', ' '])
            || part.starts_with(' ')
            || part.chars().any(char::is_control)
            || reserved(part)
        {
            return Err(CoreError::InvalidImport(format!(
                "unsafe relative path: {value}"
            )));
        }
        output.push(part);
    }
    if output.as_os_str().is_empty()
        || output
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(CoreError::InvalidImport(format!(
            "unsafe relative path: {value}"
        )));
    }
    Ok(output)
}

fn reserved(value: &str) -> bool {
    let stem = value
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

pub fn component(value: &str) -> Result<(), CoreError> {
    let path = relative(value)?;
    if path.components().count() != 1 || value.contains("..") {
        return Err(CoreError::InvalidImport(format!(
            "invalid path component: {value}"
        )));
    }
    Ok(())
}

pub fn id(value: &str) -> Result<(), CoreError> {
    component(value)?;
    if value.len() > 64
        || !value
            .bytes()
            .next()
            .is_some_and(|first| first.is_ascii_alphanumeric())
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return Err(CoreError::InvalidImport("mod ID must begin with a letter or digit and contain only letters, digits, '.', '_' or '-' (maximum 64 characters)".into()));
    }
    Ok(())
}

pub fn version(value: &str) -> Result<(), CoreError> {
    if value.len() > 128 || value.trim() != value {
        return Err(CoreError::InvalidImport(
            "version must be 1–128 characters without leading or trailing whitespace".into(),
        ));
    }
    component(value)
}

pub fn key(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_lowercase()
}

pub(super) fn staged_root(staging: &Path, payload: &str) -> Result<Option<PathBuf>, CoreError> {
    let relative = relative(payload)?;
    if relative.file_name().and_then(|name| name.to_str()) != Some("payload") {
        return Ok(None);
    }
    let Some(parent) = relative.parent().and_then(Path::parent) else {
        return Ok(None);
    };
    Ok((!parent.as_os_str().is_empty()).then(|| staging.join(parent)))
}

pub(super) fn mod_root(
    connection: &rusqlite::Connection,
    staging: &Path,
    id: &str,
) -> Result<PathBuf, CoreError> {
    use rusqlite::OptionalExtension;
    let payload: Option<String> = connection
        .query_row(
            "SELECT payload_path FROM mod_versions WHERE mod_id=?1 ORDER BY id LIMIT 1",
            [id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(payload
        .as_deref()
        .map(|payload| staged_root(staging, payload))
        .transpose()?
        .flatten()
        .unwrap_or_else(|| staging.join(id)))
}

pub fn known_destination(path: &str) -> Option<String> {
    let parts: Vec<_> = path.split('/').collect();
    if let Some(destination) = addon_pack_destination(path) {
        return Some(destination);
    }
    let roots = ["plugins", "mods", "scripts", "packages", "profiles"];
    let index = parts
        .iter()
        .position(|part| roots.iter().any(|root| part.eq_ignore_ascii_case(root)));
    if let Some(index) = index
        && (index == 0
            || index == 1
            || parts[1..index].iter().all(|part| {
                ["bin", "game", "content", "root"]
                    .iter()
                    .any(|wrapper| part.eq_ignore_ascii_case(wrapper))
            }))
    {
        return Some(parts[index..].join("/"));
    }

    let relative = if parts.len() > 1
        && ["bin", "game", "content", "root"]
            .iter()
            .any(|wrapper| parts[0].eq_ignore_ascii_case(wrapper))
    {
        &parts[1..]
    } else {
        &parts
    };
    if relative.len() == 1 {
        let name = relative[0];
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".asi") {
            return Some(format!("plugins/{name}"));
        }
        if lower.ends_with(".luau") {
            return Some(format!("scripts/{name}"));
        }
        if matches!(
            lower.as_str(),
            "xinput1_4.dll" | "vicehook.dll" | "vise_core.dll" | "vise.ini" | "vicehook.ini"
        ) {
            return Some(name.into());
        }
    }
    None
}

pub(super) struct CompanionRoot {
    base: String,
    folder: &'static str,
}

pub(super) fn companion_root(paths: &[&str]) -> Option<CompanionRoot> {
    let mut found = Vec::new();
    for path in paths {
        let parts = path.split('/').collect::<Vec<_>>();
        let (base, name) = match parts.as_slice() {
            [name] => (String::new(), *name),
            [wrapper, name]
                if ![
                    "docs", "examples", "optional", "source", "src", "build", "dist", ".git",
                    ".github", "__macosx", "plugins", "scripts", "mods", "packages", "profiles",
                ]
                .iter()
                .any(|part| wrapper.eq_ignore_ascii_case(part)) =>
            {
                (wrapper.to_string(), *name)
            }
            _ => continue,
        };
        let extension = Path::new(name)
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let folder = match extension.as_str() {
            "asi" => "plugins",
            "luau" | "lua" => "scripts",
            _ => continue,
        };
        if !found
            .iter()
            .any(|(old_base, old_folder)| old_base == &base && old_folder == &folder)
        {
            found.push((base, folder));
        }
    }
    if found.len() != 1 {
        return None;
    }
    let (base, folder) = found.pop()?;
    Some(CompanionRoot { base, folder })
}

pub(super) fn companion_destination(path: &str, root: &CompanionRoot) -> Option<String> {
    if Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("dll"))
    {
        return None;
    }
    let relative = if root.base.is_empty() {
        path
    } else {
        path.strip_prefix(&format!("{}/", root.base))?
    };
    if relative.is_empty() {
        return None;
    }
    Some(format!("{}/{relative}", root.folder))
}

fn addon_pack_destination(path: &str) -> Option<String> {
    let parts = path.split('/').collect::<Vec<_>>();
    let index = parts
        .iter()
        .position(|part| part.eq_ignore_ascii_case("addon-packs"))?;
    if index + 1 >= parts.len() {
        return None;
    }
    let root = if index > 0 && parts[index - 1].eq_ignore_ascii_case("mods") {
        index - 1
    } else {
        index
    };
    if root > 1
        && !parts[1..root].iter().all(|part| {
            ["bin", "game", "content", "root"]
                .iter()
                .any(|wrapper| part.eq_ignore_ascii_case(wrapper))
        })
    {
        return None;
    }
    Some(format!("mods/addon-packs/{}", parts[index + 1..].join("/")))
}

pub fn asi_mod_destination(path: &str) -> Option<String> {
    if addon_pack_destination(path).is_some() {
        return None;
    }
    let parts = path.split('/').collect::<Vec<_>>();
    let index = parts
        .iter()
        .position(|part| part.eq_ignore_ascii_case("mods"))?;
    if index + 1 >= parts.len() {
        return None;
    }
    Some(format!("plugins/{}", parts[index + 1..].join("/")))
}

pub fn is_metadata(path: &str) -> bool {
    matches!(
        Path::new(path)
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("vmod.json" | "mod.json" | "vise.mod.json" | "mods.json")
    )
}

pub fn is_manifest(path: &str) -> bool {
    let name = Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    is_metadata(path) || name == "vise-bundle.json" || name.starts_with("manifest.")
}

pub fn vise_runtime_data(path: &str) -> bool {
    let lower = path.replace('\\', "/").to_ascii_lowercase();
    let parts = lower.split('/').collect::<Vec<_>>();
    matches!(
        parts.as_slice(),
        ["scripts", ".data", ..] | ["bin", "scripts", ".data", ..]
    )
}

pub fn is_config(path: &str) -> bool {
    let lower = path.replace('\\', "/").to_ascii_lowercase();
    let parts = lower.split('/').collect::<Vec<_>>();
    if vise_runtime_data(path)
        || parts.iter().any(|part| {
            matches!(
                *part,
                "profiles" | "locales" | "localization" | "translations" | "i18n"
            )
        })
        || is_metadata(path)
    {
        return false;
    }
    let name = parts.last().copied().unwrap_or_default();
    // Manifests describe the mod and have to match its version.
    if is_manifest(path) {
        return false;
    }
    if name.ends_with(".txt")
        && (name.contains("config") || name.contains("setting") || name.contains("preference"))
        && !parts
            .iter()
            .any(|part| matches!(*part, "docs" | "examples" | "documentation"))
        && ![
            "readme",
            "changelog",
            "license",
            "example",
            "sample",
            "template",
        ]
        .iter()
        .any(|word| name.contains(word))
    {
        return true;
    }
    if [".ini", ".cfg", ".conf", ".config", ".toml", ".yaml", ".yml"]
        .iter()
        .any(|extension| name.ends_with(extension))
    {
        return true;
    }
    if name.ends_with(".xml")
        && (name.contains("config")
            || name.contains("setting")
            || parts
                .iter()
                .any(|part| matches!(*part, "config" | "settings")))
    {
        return true;
    }
    name.ends_with(".json")
        && (name.contains("config")
            || name.contains("setting")
            || name.contains("preference")
            || parts
                .iter()
                .any(|part| matches!(*part, "config" | "settings")))
}

pub fn config_for(destination: &str, override_value: Option<bool>) -> bool {
    !vise_runtime_data(destination) && override_value.unwrap_or_else(|| is_config(destination))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infers_known_roots_wrappers_and_filename_destinations() {
        assert_eq!(
            known_destination("bin/plugins/mod.asi").as_deref(),
            Some("plugins/mod.asi")
        );
        assert_eq!(
            known_destination("content/scripts/main.luau").as_deref(),
            Some("scripts/main.luau")
        );
        assert_eq!(
            known_destination("wrapper/bin/plugins/mod.asi").as_deref(),
            Some("plugins/mod.asi")
        );
        assert_eq!(
            known_destination("mod.asi").as_deref(),
            Some("plugins/mod.asi")
        );
        assert_eq!(
            known_destination("main.luau").as_deref(),
            Some("scripts/main.luau")
        );
        assert_eq!(
            known_destination("xinput1_4.dll").as_deref(),
            Some("xinput1_4.dll")
        );
        assert_eq!(known_destination("unknown.dll"), None);
    }

    #[test]
    fn addon_packs_use_the_game_mods_destination_under_wrappers() {
        for (path, expected) in [
            (
                "addon-packs/Example/data.bin",
                "mods/addon-packs/Example/data.bin",
            ),
            (
                "mods/addon-packs/Example/data.bin",
                "mods/addon-packs/Example/data.bin",
            ),
            (
                "wrapper/addon-packs/Example/data.bin",
                "mods/addon-packs/Example/data.bin",
            ),
            (
                "wrapper/bin/mods/ADDON-PACKS/Example/data.bin",
                "mods/addon-packs/Example/data.bin",
            ),
        ] {
            assert_eq!(known_destination(path).as_deref(), Some(expected));
            assert_eq!(addon_pack_destination(path).as_deref(), Some(expected));
        }

        assert_eq!(addon_pack_destination("addon-packs-other/data.bin"), None);
        assert_eq!(
            addon_pack_destination("wrapper/other/addon-packs/data.bin"),
            None
        );
        assert_eq!(asi_mod_destination("mods/addon-packs/Example.asi"), None);
        assert_eq!(
            asi_mod_destination("mods/Example.asi").as_deref(),
            Some("plugins/Example.asi")
        );
    }

    #[test]
    fn companion_roots_require_an_unambiguous_runtime_anchor() {
        let anchor = companion_root(&["helpme.luau", "helpme/answer.opus"]).unwrap();
        assert_eq!(
            companion_destination("helpme/answer.opus", &anchor).as_deref(),
            Some("scripts/helpme/answer.opus")
        );
        assert!(companion_root(&["helpme.luau", "other.asi", "assets/data.bin"]).is_none());
        assert!(companion_root(&["docs/example.luau", "assets/data.bin"]).is_none());
    }

    #[test]
    fn identifies_configuration_without_treating_profiles_or_locales_as_config() {
        assert!(is_config("plugins/foo.ini"));
        assert!(is_config("plugins/foo/settings.json"));
        assert!(is_config("scripts/rv_config.txt"));
        assert!(is_config("plugins/mod-settings.txt"));
        assert!(!is_config("docs/configuration.txt"));
        assert!(!is_config("plugins/config-example.txt"));
        assert!(!is_config("plugins/rv_config.lua"));
        assert!(!is_config("profiles/1.0.2.1.json"));
        assert!(!is_config("plugins/vise-menu/locales/en.json"));
        assert!(!is_config("packages/foo/vise.mod.json"));
        assert!(!is_config("mods/scripts/foo/manifest.ini"));
        assert!(!is_config("scripts/.data/sample/settings.json"));
        assert!(!is_config("bin/scripts/.data/sample.ini"));
        assert!(is_config("scripts/.data-other/sample.ini"));
        assert!(is_config("plugins/.data/sample.ini"));
        assert!(config_for("plugins/data.bin", Some(true)));
        assert!(!config_for("scripts/.data/sample.ini", Some(true)));
        assert!(!config_for("plugins/foo.ini", Some(false)));
        assert!(config_for("plugins/foo.ini", None));
    }
}
