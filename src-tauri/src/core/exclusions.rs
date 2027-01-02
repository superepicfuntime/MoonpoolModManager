use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::catalog::Catalog;
use super::error::CoreError;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Exclusions {
    pub global: Vec<String>,
    pub mod_patterns: Vec<String>,
}

impl Catalog {
    pub fn exclusions(&self, mod_id: Option<String>) -> Result<Exclusions, CoreError> {
        let connection = self.connect()?;
        let global = patterns(&connection, None)?;
        let mod_patterns = if let Some(mod_id) = mod_id {
            patterns(&connection, Some(&mod_id))?
        } else {
            Vec::new()
        };
        Ok(Exclusions {
            global,
            mod_patterns,
        })
    }

    pub fn set_exclusions(
        &self,
        mod_id: Option<String>,
        patterns: Vec<String>,
    ) -> Result<(), CoreError> {
        let patterns = normalize(patterns)?;
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        if let Some(mod_id) = mod_id.as_ref() {
            let exists = transaction
                .query_row("SELECT 1 FROM mods WHERE id=?1", [mod_id], |_| Ok(()))
                .optional()?
                .is_some();
            if !exists {
                return Err(CoreError::InvalidImport("mod not found".into()));
            }
            transaction.execute("DELETE FROM mod_exclusions WHERE mod_id=?1", [mod_id])?;
            for pattern in &patterns {
                transaction.execute(
                    "INSERT INTO mod_exclusions (mod_id, pattern) VALUES (?1, ?2)",
                    params![mod_id, pattern],
                )?;
            }
            transaction.execute("INSERT INTO history (profile_id, mod_id, action, detail) VALUES ((SELECT id FROM active_profile), ?1, 'exclusions_saved', 'Updated mod exclusions')", [mod_id])?;
        } else {
            transaction.execute(
                "DELETE FROM profile_exclusions WHERE profile_id=(SELECT id FROM active_profile)",
                [],
            )?;
            for pattern in &patterns {
                transaction.execute(
                    "INSERT INTO profile_exclusions (profile_id, pattern) VALUES ((SELECT id FROM active_profile), ?1)",
                    [pattern],
                )?;
            }
            transaction.execute("INSERT INTO history (profile_id, action, detail) VALUES ((SELECT id FROM active_profile), 'exclusions_saved', 'Updated global exclusions')", [])?;
        }
        if let Some(mod_id) = &mod_id {
            super::staging_recovery::write_mod(&transaction, mod_id)?;
        }
        transaction.commit()?;
        Ok(())
    }
}

pub(super) fn matcher(connection: &Connection, mod_id: &str) -> Result<GlobSet, CoreError> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns(connection, None)?
        .into_iter()
        .chain(patterns(connection, Some(mod_id))?)
    {
        builder.add(
            GlobBuilder::new(&pattern)
                .literal_separator(true)
                .case_insensitive(true)
                .build()
                .map_err(|error| {
                    CoreError::InvalidImport(format!("invalid exclusion {pattern}: {error}"))
                })?,
        );
    }

    builder
        .build()
        .map_err(|error| CoreError::InvalidImport(error.to_string()))
}

pub(super) fn matching_pattern(
    patterns: &[String],
    path: &str,
) -> Result<Option<String>, CoreError> {
    for pattern in patterns {
        let glob = GlobBuilder::new(pattern)
            .literal_separator(true)
            .case_insensitive(true)
            .build()
            .map_err(|error| {
                CoreError::InvalidImport(format!("invalid exclusion {pattern}: {error}"))
            })?;
        if glob.compile_matcher().is_match(path) {
            return Ok(Some(pattern.clone()));
        }
    }
    Ok(None)
}

pub(super) fn automatic(path: &str) -> Option<&'static str> {
    let lower = path.replace('\\', "/").to_ascii_lowercase();
    let parts = lower.split('/').collect::<Vec<_>>();
    let name = parts.last().copied().unwrap_or_default();
    if asset(name) {
        return None;
    }
    if matches!(
        name.rsplit('.').next(),
        Some("cmd" | "bat" | "ps1" | "vbs" | "wsf")
    ) || matches!(name.rsplit('.').next(), Some("sh" | "py" | "js"))
        && ["install", "installer", "setup", "uninstall", "uninstaller"]
            .iter()
            .any(|word| {
                let stem = name.split('.').next().unwrap_or_default();
                stem == *word
                    || stem.starts_with(&format!("{word}-"))
                    || stem.starts_with(&format!("{word}_"))
            })
    {
        return Some("installation script");
    }
    if parts
        .iter()
        .any(|part| matches!(*part, ".git" | ".github" | "__macosx" | "docs" | "examples"))
    {
        return Some("documentation or repository metadata");
    }
    let stem = name.split('.').next().unwrap_or_default();
    if matches!(name, "thumbs.db" | ".ds_store")
        || [
            "readme",
            "license",
            "licence",
            "changelog",
            "changes",
            "third-party",
            "third_party",
            "thirdparty",
            "notice",
            "notices",
            "contributing",
            "authors",
            "credits",
            "security",
            "code_of_conduct",
            "code-of-conduct",
        ]
        .iter()
        .any(|word| {
            stem == *word
                || stem.starts_with(&format!("{word}-"))
                || stem.starts_with(&format!("{word}_"))
        })
        || name.starts_with("third-party-notices")
        || name.ends_with(".sha256")
        || name.ends_with(".bak")
        || name.ends_with(".tmp")
    {
        return Some("backup, checksum, or documentation file");
    }
    None
}

pub(super) fn asset(name: &str) -> bool {
    matches!(
        name.rsplit('.').next(),
        Some(
            "png"
                | "jpg"
                | "jpeg"
                | "gif"
                | "webp"
                | "svg"
                | "ico"
                | "bmp"
                | "tif"
                | "tiff"
                | "dds"
                | "tga"
                | "hdr"
                | "exr"
                | "ktx"
                | "ktx2"
                | "fbx"
                | "obj"
                | "mtl"
                | "gltf"
                | "glb"
                | "dae"
                | "blend"
                | "3ds"
                | "stl"
                | "ply"
                | "mdl"
                | "mesh"
                | "ydr"
                | "ytd"
                | "yft"
                | "ybn"
                | "ytyp"
                | "ypt"
                | "wav"
                | "wave"
                | "mp3"
                | "ogg"
                | "oga"
                | "flac"
                | "aac"
                | "m4a"
                | "wma"
                | "opus"
                | "aif"
                | "aiff"
                | "bank"
                | "wem"
                | "mp4"
                | "webm"
                | "mov"
                | "avi"
                | "mkv"
                | "ttf"
                | "otf"
                | "woff"
                | "woff2"
        )
    )
}

pub(super) fn patterns(
    connection: &Connection,
    mod_id: Option<&str>,
) -> Result<Vec<String>, CoreError> {
    if let Some(mod_id) = mod_id {
        let mut query = connection
            .prepare("SELECT pattern FROM mod_exclusions WHERE mod_id=?1 ORDER BY pattern")?;
        let rows = query.query_map([mod_id], |row| row.get(0))?;
        rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
    } else {
        let mut query = connection.prepare(
            "SELECT pattern FROM profile_exclusions WHERE profile_id=(SELECT id FROM active_profile) ORDER BY pattern",
        )?;
        let rows = query.query_map([], |row| row.get(0))?;
        rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
    }
}

pub(super) fn normalize(patterns: Vec<String>) -> Result<Vec<String>, CoreError> {
    let mut result = Vec::new();
    for pattern in patterns {
        let pattern = pattern.trim().replace('\\', "/");
        if pattern.is_empty() {
            continue;
        }
        if pattern.starts_with('/')
            || pattern.contains(':')
            || pattern.split('/').any(|part| part == "..")
        {
            return Err(CoreError::InvalidImport(format!(
                "invalid exclusion path: {pattern}"
            )));
        }
        GlobBuilder::new(&pattern)
            .literal_separator(true)
            .case_insensitive(true)
            .build()
            .map_err(|error| {
                CoreError::InvalidImport(format!("invalid exclusion {pattern}: {error}"))
            })?;
        if !result.iter().any(|existing| existing == &pattern) {
            result.push(pattern);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::catalog::catalog_path;

    #[test]
    fn matches_root_and_nested_globs_case_insensitively() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        catalog
            .set_exclusions(None, vec!["**/*.bak".into(), "plugins/locales/**".into()])
            .unwrap();
        let connection = catalog.connect().unwrap();
        let matcher = matcher(&connection, "sample").unwrap();
        assert!(matcher.is_match("file.bak"));
        assert!(matcher.is_match("plugins/FILE.BAK"));
        assert!(matcher.is_match("plugins/locales/en.json"));
        assert!(!matcher.is_match("plugins/main.asi"));
        assert!(
            catalog
                .set_exclusions(None, vec!["../escape".into()])
                .is_err()
        );
    }

    #[test]
    fn automatic_rules_only_match_obvious_nonruntime_files() {
        assert!(automatic("wrapper/docs/readme.md").is_some());
        assert!(automatic("plugins/config.bak").is_some());
        assert!(automatic("__MACOSX/._file").is_some());
        assert!(automatic("plugins/config.ini").is_none());
        assert!(automatic("scripts/main.luau").is_none());
    }

    #[test]
    fn installation_scripts_and_documentation_are_excluded_but_assets_are_not() {
        for path in [
            "install.cmd",
            "wrapper/SETUP.BAT",
            "scripts/install.ps1",
            "setup.sh",
            "wrapper/THIRD-PARTY-NOTICES.md",
            "LICENSE.txt",
            "CHANGELOG.md",
            "README",
            "docs/guide.txt",
        ] {
            assert!(automatic(path).is_some(), "{path}");
        }
        for path in [
            "assets/logo.png",
            "docs/screenshot.jpg",
            "examples/model.glb",
            "assets/sound.ogg",
            "plugins/textures/skin.dds",
            "scripts/main.luau",
            "scripts/install-data.json",
            "plugins/config.ini",
            "assets/readme.png",
        ] {
            assert!(automatic(path).is_none(), "{path}");
        }
    }
}
