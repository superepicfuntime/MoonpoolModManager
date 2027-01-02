use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::catalog::Catalog;
use super::dependencies::{self, Dependency};
use super::error::CoreError;
use super::files::set_readonly;
use super::paths;

const MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 10_000;
const VERSION_SELECTION: &str = "WITH latest AS (SELECT id, mod_id, version, ROW_NUMBER() OVER (PARTITION BY mod_id ORDER BY imported_at DESC, id DESC) AS rank FROM mod_versions), active AS (SELECT v.mod_id, v.version FROM mod_versions v JOIN deployments d ON d.version_id=v.id WHERE d.profile_id=(SELECT id FROM active_profile) AND d.status='enabled'), selected AS (SELECT l.mod_id, l.version latest_version, a.version active_version, EXISTS (SELECT 1 FROM deployments d WHERE d.version_id=l.id AND d.profile_id=(SELECT id FROM active_profile) AND d.status='disabled') latest_disabled, COALESCE(CASE WHEN EXISTS (SELECT 1 FROM deployments d WHERE d.version_id=l.id AND d.profile_id=(SELECT id FROM active_profile) AND d.status='disabled') THEN a.version END,l.version) version FROM latest l LEFT JOIN active a ON a.mod_id=l.mod_id WHERE l.rank=1)";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Archive,
    Folder,
    Standalone,
}

pub fn classify_path(path: &str) -> Result<SourceKind, CoreError> {
    let path = Path::new(path);
    let metadata = fs::symlink_metadata(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            invalid(format!("dropped path is unavailable: {}", path.display()))
        } else {
            error.into()
        }
    })?;
    if metadata.file_type().is_symlink() {
        return Err(invalid("dropped paths cannot be symbolic links"));
    }
    if metadata.is_dir() {
        return Ok(SourceKind::Folder);
    }
    if !metadata.is_file() {
        return Err(invalid("drop a mod folder, archive, .asi, or .dll file"));
    }
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("zip" | "vmod" | "7z" | "rar") => Ok(SourceKind::Archive),
        Some("asi" | "dll") => Ok(SourceKind::Standalone),
        _ => Err(invalid(
            "unsupported drop; choose a mod folder, .zip, .vmod, .7z, .rar, .asi, or .dll file",
        )),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportFile {
    pub path: String,
    pub destination: Option<String>,
    pub suggested_destination: Option<String>,
    pub size: u64,
    pub sha256: String,
    pub metadata: bool,
    #[serde(default)]
    pub optional: bool,
    #[serde(default)]
    pub auto_excluded: bool,
    #[serde(default)]
    pub automatic: bool,
    #[serde(default)]
    pub exclusion_reason: Option<String>,
    #[serde(default)]
    pub config: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModMetadata {
    pub dependencies: Option<Vec<Dependency>>,
    pub exclusions: Option<Vec<String>>,
    pub config_files: Option<Vec<String>>,
    pub destinations: Option<HashMap<String, String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Inspection {
    pub token: String,
    pub source: SourceKind,
    pub original_name: String,
    pub source_path: String,
    pub id: Option<String>,
    pub name: Option<String>,
    pub version: Option<String>,
    pub files: Vec<ImportFile>,
    pub dependencies: Vec<Dependency>,
    #[serde(default)]
    pub loader: bool,
    #[serde(default)]
    pub metadata: Option<ModMetadata>,
    #[serde(default)]
    pub metadata_warnings: Vec<String>,
    #[serde(default)]
    pub compat_options: Vec<super::compat::OptionRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Destination {
    pub path: String,
    pub destination: Option<String>,
    #[serde(default)]
    pub exclude: bool,
    #[serde(default)]
    pub config_override: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportDecision {
    pub destination: Option<String>,
    pub exclude: bool,
    #[serde(default)]
    pub config_override: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageRequest {
    pub token: String,
    pub id: String,
    pub name: String,
    pub version: String,
    pub destinations: Vec<Destination>,
    #[serde(default)]
    pub dependencies: Vec<Dependency>,
    #[serde(default)]
    pub exclusions: Option<Vec<String>>,
    #[serde(default)]
    pub source_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogMod {
    pub id: String,
    pub name: String,
    pub version: String,
    pub source: String,
    pub status: String,
    pub repository: Option<String>,
    pub source_url: Option<String>,
    pub added_at: String,
    #[serde(default)]
    pub loader: bool,
    #[serde(default)]
    pub settings_available: Option<bool>,
    #[serde(default)]
    pub new_config_defaults: bool,
}

#[derive(Default)]
pub(super) struct Limits {
    bytes: u64,
    entries: usize,
}

impl Limits {
    fn add(&mut self, size: u64) -> Result<(), CoreError> {
        self.entry()?;
        self.bytes = self
            .bytes
            .checked_add(size)
            .ok_or_else(|| invalid("archive exceeds the 2 GB limit"))?;
        if self.bytes > MAX_BYTES {
            return Err(invalid("import exceeds 2 GB uncompressed"));
        }
        Ok(())
    }

    fn entry(&mut self) -> Result<(), CoreError> {
        self.entries += 1;
        if self.entries > MAX_ENTRIES {
            return Err(invalid("import exceeds 10,000 entries"));
        }
        Ok(())
    }
}

impl Catalog {
    pub fn set_mod_source_url(
        &self,
        mod_id: String,
        url: Option<String>,
    ) -> Result<Option<String>, CoreError> {
        paths::id(&mod_id)?;
        let url = manual_source_url(url)?;
        if let Some(repository) = url
            .as_deref()
            .and_then(super::git_sources::repository_from_source)
        {
            self.set_repository(mod_id, Some(repository))?;
            return Ok(None);
        }
        let connection = self.connect()?;
        let exists = connection
            .query_row("SELECT 1 FROM mods WHERE id=?1", [&mod_id], |_| Ok(()))
            .optional()?
            .is_some();
        if !exists {
            return Err(invalid("mod not found"));
        }
        if url.is_some() {
            let repository: Option<String> = connection.query_row(
                "SELECT repository FROM mods WHERE id=?1",
                [&mod_id],
                |row| row.get(0),
            )?;
            if repository
                .as_ref()
                .is_some_and(|value| !value.trim().is_empty())
            {
                return Err(invalid(
                    "remove the Git repository before setting a manual source URL",
                ));
            }
        }
        let previous = connection.query_row(
            "SELECT source_url FROM mods WHERE id=?1",
            [&mod_id],
            |row| row.get::<_, Option<String>>(0),
        )?;
        if previous != url {
            connection.execute("DELETE FROM update_cache WHERE mod_id=?1", [&mod_id])?;
            connection.execute("DELETE FROM update_checks WHERE mod_id=?1", [&mod_id])?;
        }
        connection.execute(
            "UPDATE mods SET source_url=?1 WHERE id=?2",
            params![url, mod_id],
        )?;
        Ok(url)
    }

    pub fn inspect_import(
        &self,
        path: String,
        source: SourceKind,
    ) -> Result<Inspection, CoreError> {
        self.inspect_source(path, source, false)
    }

    pub fn inspect_loader(&self, path: String) -> Result<Inspection, CoreError> {
        self.inspect_source(path, SourceKind::Archive, true)
    }

    fn inspect_source(
        &self,
        path: String,
        source: SourceKind,
        force_loader: bool,
    ) -> Result<Inspection, CoreError> {
        let staging = self.staging()?;
        let metadata = fs::symlink_metadata(Path::new(&path))
            .map_err(|error| import_io(error, "read the selected source"))?;
        if metadata.file_type().is_symlink() {
            return Err(invalid("symbolic links are not accepted as import sources"));
        }
        let source_path = dunce::canonicalize(Path::new(&path))
            .map_err(|error| import_io(error, "read the selected source"))?;
        let original_name = source_path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| invalid("source has no filename"))?
            .to_owned();
        let loader =
            force_loader || (source == SourceKind::Archive && loader_archive(&original_name));
        if source == SourceKind::Folder && !metadata.is_dir() {
            return Err(invalid("choose a folder for this source"));
        }
        if source != SourceKind::Folder && !metadata.is_file() {
            return Err(invalid("choose a file for this source"));
        }
        if source == SourceKind::Archive
            && !matches!(
                source_path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(str::to_ascii_lowercase)
                    .as_deref(),
                Some("zip" | "vmod" | "7z" | "rar")
            )
        {
            return Err(invalid(
                "only ZIP, .vmod, 7z and RAR archives are supported",
            ));
        }
        if source == SourceKind::Standalone
            && !matches!(
                source_path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(str::to_ascii_lowercase)
                    .as_deref(),
                Some("asi" | "dll")
            )
        {
            return Err(invalid("standalone imports must be .asi or .dll files"));
        }
        if source == SourceKind::Folder
            && (source_path.starts_with(&staging) || staging.starts_with(&source_path))
        {
            return Err(invalid(
                "the selected folder cannot overlap the staging folder",
            ));
        }
        let imports = staging.join(".modmanager").join("imports");
        managed_dir(&staging, &[".modmanager", "imports"])?;
        let temp = tempfile::Builder::new()
            .prefix("review-")
            .tempdir_in(&imports)
            .map_err(|error| import_io(error, "create the import temporary folder"))?;
        let token = Uuid::new_v4().to_string();
        let token_root = imports.join(&token);
        let temp_path = temp.keep();
        fs::rename(&temp_path, &token_root)
            .map_err(|error| import_io(error, "prepare the import temporary folder"))?;
        let result = (|| {
            let payload = token_root.join("payload");
            fs::create_dir_all(&payload)?;
            let mut limits = Limits::default();
            match source {
                SourceKind::Archive => {
                    let original = token_root.join("source").join(&original_name);
                    fs::create_dir_all(
                        original
                            .parent()
                            .ok_or_else(|| invalid("invalid archive filename"))?,
                    )?;
                    fs::copy(&source_path, &original)?;
                    extract(&original, &payload, &mut limits)?;
                }
                SourceKind::Folder => copy_folder(&source_path, &payload, &mut limits)?,
                SourceKind::Standalone => {
                    limits.add(metadata.len())?;
                    let file = paths::relative(&original_name)?;
                    write_file(
                        &payload.join(file),
                        &mut File::open(&source_path)?,
                        metadata.len(),
                    )?;
                }
            }
            let mut files = collect(&payload, &payload)?;
            if files.is_empty() {
                return Err(invalid("the source contains no regular files"));
            }
            let metadata = if loader {
                Metadata::default()
            } else {
                read_metadata(&payload, &files)?
            };
            let metadata_fields = metadata.fields();
            let metadata_warnings = metadata.warnings.clone();
            let file_paths = files
                .iter()
                .map(|file| file.path.as_str())
                .collect::<Vec<_>>();
            let companion_root = paths::companion_root(&file_paths);
            let asi_mods = !loader
                && metadata.package.is_none()
                && files.iter().any(|file| {
                    file.path.to_ascii_lowercase().ends_with(".asi")
                        && paths::asi_mod_destination(&file.path).is_some()
                })
                && !files
                    .iter()
                    .any(|file| file.path.to_ascii_lowercase().ends_with(".dll"));
            let generic_folder =
                source == SourceKind::Folder && generic_folder_name(&original_name);
            let inferred_id = if loader {
                Some("vise".to_string())
            } else {
                metadata.id.clone().or_else(|| {
                    if generic_folder {
                        None
                    } else {
                        infer_identity(&original_name, source == SourceKind::Folder).id
                    }
                })
            };
            let global_exclusions = self.exclusions(inferred_id.clone())?;
            let compat = if let Some(id) = &inferred_id {
                self.compat(id)?
            } else {
                None
            };
            let compat_options = compat
                .as_ref()
                .map(|value| value.options.clone())
                .unwrap_or_default();
            let game = self.settings()?.game_path.map(PathBuf::from);
            for file in &mut files {
                if loader {
                    file.destination = loader_destination(&file.path);
                    file.optional = file.destination.is_none();
                    file.auto_excluded = file.optional;
                    if file.optional {
                        file.exclusion_reason = Some("Not part of the VISE runtime".into());
                    }
                } else if source == SourceKind::Standalone {
                    let folder = native_folder(&file.path);
                    let suggested = format!("{folder}/{}", file.path);
                    let folder_exists =
                        game.as_ref().is_some_and(|game| game.join(folder).is_dir());
                    file.destination = folder_exists.then_some(suggested.clone());
                    file.suggested_destination = Some(suggested);
                } else {
                    file.destination = metadata_fields
                        .as_ref()
                        .and_then(|fields| fields.destinations.as_ref())
                        .and_then(|destinations| {
                            destinations
                                .iter()
                                .find(|(path, _)| path.eq_ignore_ascii_case(&file.path))
                                .map(|(_, destination)| destination.clone())
                        })
                        .or_else(|| {
                            compat
                                .as_ref()
                                .and_then(|value| super::compat::destination(value, &file.path))
                        })
                        .or_else(|| {
                            metadata
                                .package
                                .as_ref()
                                .and_then(|(prefix, id)| {
                                    let path = file.path.strip_prefix(prefix).unwrap_or(&file.path);
                                    if prefix.is_empty() || file.path.starts_with(prefix) {
                                        Some(format!("packages/{id}/{path}"))
                                    } else {
                                        None
                                    }
                                })
                                .or_else(|| {
                                    if asi_mods {
                                        paths::asi_mod_destination(&file.path)
                                    } else {
                                        None
                                    }
                                })
                                .or_else(|| paths::known_destination(&file.path))
                                .or_else(|| {
                                    if file.metadata {
                                        None
                                    } else {
                                        companion_root.as_ref().and_then(|root| {
                                            paths::companion_destination(&file.path, root)
                                        })
                                    }
                                })
                        });
                    if let Some(value) = &compat
                        && let Some(option) = super::compat::option(value, &file.path)?
                    {
                        file.optional = true;
                        if !option.default {
                            file.destination = None;
                            file.auto_excluded = true;
                            file.exclusion_reason = Some(format!("Optional: {}", option.name));
                        }
                        if let Some(destination) = option.destinations.get(&file.path) {
                            file.suggested_destination = Some(destination.clone());
                            if option.default {
                                file.destination = Some(destination.clone());
                            }
                        }
                        if file.path.to_ascii_lowercase().ends_with(".so") {
                            file.destination = None;
                            file.suggested_destination = None;
                            file.exclusion_reason = Some("Linux-only optional file".into());
                        }
                    }
                    if file.destination.is_none()
                        && file.suggested_destination.is_none()
                        && !file.metadata
                        && is_native(&file.path)
                    {
                        file.suggested_destination = Some(format!(
                            "{}/{}",
                            native_folder(&file.path),
                            Path::new(&file.path)
                                .file_name()
                                .and_then(|name| name.to_str())
                                .ok_or_else(|| invalid("invalid filename"))?
                        ));
                    }
                }
                file.config = metadata_fields
                    .as_ref()
                    .and_then(|fields| fields.config_files.as_ref())
                    .is_some_and(|patterns| {
                        patterns.iter().any(|pattern| {
                            metadata_matches(pattern, &file.path)
                                || file.destination.as_deref().is_some_and(|destination| {
                                    metadata_matches(pattern, destination)
                                })
                        })
                    });
                if !loader {
                    let explicit_manifest = metadata_fields
                        .as_ref()
                        .and_then(|fields| fields.destinations.as_ref())
                        .is_some_and(|destinations| {
                            destinations
                                .iter()
                                .any(|(path, _)| path.eq_ignore_ascii_case(&file.path))
                        });
                    let automatic = if explicit_manifest {
                        None
                    } else {
                        super::exclusions::automatic(&file.path)
                    };
                    if let Some(value) = &compat
                        && super::compat::excluded(value, &file.path)?
                    {
                        file.destination = None;
                        file.optional = true;
                        file.auto_excluded = true;
                        file.exclusion_reason = Some("Excluded by compatibility file".into());
                        file.automatic = true;
                    }
                    file.automatic = automatic.is_some();
                    let global = super::exclusions::matching_pattern(
                        &global_exclusions.global,
                        file.destination.as_deref().unwrap_or(&file.path),
                    )?
                    .or(super::exclusions::matching_pattern(
                        &global_exclusions.global,
                        &file.path,
                    )?);
                    let per_mod = super::exclusions::matching_pattern(
                        &global_exclusions.mod_patterns,
                        file.destination.as_deref().unwrap_or(&file.path),
                    )?
                    .or(super::exclusions::matching_pattern(
                        &global_exclusions.mod_patterns,
                        &file.path,
                    )?);
                    let manifest = if let Some(patterns) = metadata_fields
                        .as_ref()
                        .and_then(|fields| fields.exclusions.as_ref())
                    {
                        super::exclusions::matching_pattern(
                            patterns,
                            file.destination.as_deref().unwrap_or(&file.path),
                        )?
                        .or(super::exclusions::matching_pattern(patterns, &file.path)?)
                    } else {
                        None
                    };
                    if let Some(reason) = global
                        .or(per_mod)
                        .or(manifest)
                        .or_else(|| automatic.map(str::to_owned))
                    {
                        if file.suggested_destination.is_none() {
                            file.suggested_destination = file.destination.clone();
                        }
                        file.destination = None;
                        file.optional = true;
                        file.auto_excluded = true;
                        file.exclusion_reason = Some(reason);
                    }
                }
            }
            if !loader && metadata.package.is_none() {
                let native = files
                    .iter()
                    .filter_map(|file| {
                        let path = Path::new(&file.path);
                        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
                        if !matches!(extension.as_str(), "asi" | "dll") {
                            return None;
                        }
                        let stem = path.file_stem()?.to_str()?.to_ascii_lowercase();
                        let destination = file.destination.clone()?;
                        Some((stem, destination))
                    })
                    .collect::<Vec<_>>();
                for file in &mut files {
                    if !Path::new(&file.path)
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("ini"))
                    {
                        continue;
                    }
                    let Some(stem) = Path::new(&file.path)
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .map(str::to_ascii_lowercase)
                    else {
                        continue;
                    };
                    let matches = native
                        .iter()
                        .filter(|(native_stem, _)| native_stem == &stem)
                        .map(|(_, destination)| destination)
                        .collect::<Vec<_>>();
                    if matches.len() == 1 {
                        let native = Path::new(matches[0]);
                        if let (Some(parent), Some(name)) = (
                            native.parent(),
                            Path::new(&file.path)
                                .file_name()
                                .and_then(|name| name.to_str()),
                        ) {
                            file.destination =
                                Some(parent.join(name).to_string_lossy().replace('\\', "/"));
                            file.suggested_destination = None;
                        }
                    }
                }
            }
            let mut dependencies = metadata.dependencies.clone();
            if let Some(value) = &compat {
                for dependency in &value.dependencies {
                    if !dependencies
                        .iter()
                        .any(|item| item.id.eq_ignore_ascii_case(&dependency.id))
                    {
                        dependencies.push(dependency.clone());
                    }
                }
            }
            if metadata.package.is_some()
                && !dependencies
                    .iter()
                    .any(|dependency| dependency.id.eq_ignore_ascii_case("vise"))
            {
                dependencies.push(Dependency {
                    id: "vise".into(),
                    range: None,
                    optional: false,
                });
            }
            let loader_mod = if !loader {
                self.connect()
                    .and_then(|connection| loader_id(&connection))?
            } else {
                None
            };
            if !loader
                && !matches!(
                    inferred_id.as_deref(),
                    Some("vise" | "vicehook" | "vice-hook")
                )
                && inferred_id != loader_mod
                && files.iter().any(|file| {
                    file.destination.as_deref().is_some_and(|destination| {
                        destination.starts_with("plugins/") || destination.starts_with("scripts/")
                    })
                })
                && !dependencies.iter().any(|dependency| {
                    matches!(dependency.id.as_str(), "vise" | "vicehook" | "vice-hook")
                        || loader_mod.as_ref().is_some_and(|id| id == &dependency.id)
                })
            {
                let connection = self.connect()?;
                let vicehook = connection
                    .query_row(
                        "SELECT id FROM mods WHERE lower(id) IN ('vicehook','vice-hook') LIMIT 1",
                        [],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()?;
                let vise = loader_mod.is_some();
                let external_vicehook = game.as_ref().is_some_and(|game| {
                    game.join("ViceHook.dll").is_file() || game.join("vicehook.dll").is_file()
                });
                dependencies.push(Dependency {
                    id: vicehook.unwrap_or_else(|| {
                        if !vise && external_vicehook {
                            "vicehook".into()
                        } else {
                            loader_mod.clone().unwrap_or_else(|| "vise".into())
                        }
                    }),
                    range: None,
                    optional: false,
                });
            }
            let existing_loader = if loader {
                let connection = self.connect()?;
                connection
                    .query_row(
                        "SELECT id,name FROM mods WHERE loader=1 LIMIT 1",
                        [],
                        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
                    )
                    .optional()?
            } else {
                None
            };
            let inspection = Inspection {
                token,
                source,
                original_name: original_name.clone(),
                source_path: path,
                id: if loader {
                    Some(
                        existing_loader
                            .as_ref()
                            .map(|(id, _)| id.clone())
                            .unwrap_or_else(|| "vise".into()),
                    )
                } else {
                    metadata.id.or_else(|| {
                        if generic_folder {
                            None
                        } else {
                            infer_identity(&original_name, source == SourceKind::Folder).id
                        }
                    })
                },
                name: if loader {
                    Some(
                        existing_loader
                            .map(|(_, name)| name)
                            .unwrap_or_else(|| "VISE".into()),
                    )
                } else {
                    metadata.name.or_else(|| {
                        if generic_folder {
                            None
                        } else {
                            infer_identity(&original_name, source == SourceKind::Folder).name
                        }
                    })
                },
                version: if loader {
                    loader_version(&original_name)
                } else {
                    metadata.version.or_else(|| {
                        infer_identity(&original_name, source == SourceKind::Folder).version
                    })
                },
                files,
                dependencies,
                loader,
                metadata: metadata_fields,
                metadata_warnings,
                compat_options,
            };
            fs::write(
                token_root.join("inspection.json"),
                serde_json::to_vec(&inspection)
                    .map_err(|error| import_io(error, "save the import review"))?,
            )?;
            Ok(inspection)
        })();
        if result.is_err() {
            fs::remove_dir_all(&token_root)
                .map_err(|error| import_io(error, "clean the failed import"))?;
        }
        result
    }

    pub fn discard_import(&self, token: &str) -> Result<(), CoreError> {
        let root = self.import_root(token)?;
        fs::remove_dir_all(root).map_err(|error| import_io(error, "discard the import"))
    }

    pub fn stage_import(&self, mut request: StageRequest) -> Result<CatalogMod, CoreError> {
        let _critical = self.begin_critical_operation()?;
        let staging = self.staging()?;
        let root = self.import_root(&request.token)?;
        let inspection: Inspection = serde_json::from_slice(
            &fs::read(root.join("inspection.json"))
                .map_err(|error| import_io(error, "read the import review"))?,
        )
        .map_err(|error| import_io(error, "read the import review"))?;
        paths::id(&request.id)?;
        if request.id.eq_ignore_ascii_case("mods") || request.id.eq_ignore_ascii_case("backups") {
            return Err(invalid("that mod ID is reserved for manager folders"));
        }
        let mut connection = self.connect()?;
        super::staging_recovery::sync(&mut connection, &self.recovery, true)?;
        if let Some(id) = connection
            .query_row(
                "SELECT id FROM mods WHERE id=?1 COLLATE NOCASE",
                [&request.id],
                |row| row.get::<_, String>(0),
            )
            .optional()?
        {
            request.id = id;
        }
        let loader_id = loader_id(&connection)?;
        let source_url = manual_source_url(request.source_url.clone())?;
        let linked_repository = source_url
            .as_deref()
            .and_then(super::git_sources::repository_from_source);
        let source_url = if linked_repository.is_some() {
            None
        } else {
            source_url
        };
        let previous_url = connection
            .query_row(
                "SELECT source_url FROM mods WHERE id=?1",
                [&request.id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();
        let saved_url = if linked_repository.is_some() {
            None
        } else {
            source_url.clone().or(previous_url)
        };
        if source_url.is_some() {
            if inspection.source == SourceKind::Folder {
                return Err(invalid(
                    "manual source URLs are only available for archive and standalone mods",
                ));
            }
            let repository = connection
                .query_row(
                    "SELECT repository FROM mods WHERE id=?1",
                    [&request.id],
                    |row| row.get::<_, Option<String>>(0),
                )
                .optional()?
                .flatten();
            if repository
                .as_ref()
                .is_some_and(|value| !value.trim().is_empty())
            {
                return Err(invalid(
                    "remove the Git repository before setting a manual source URL",
                ));
            }
        }
        if inspection.loader && request.id != loader_id.as_deref().unwrap_or("vise") {
            return Err(invalid("use the existing VISE loader mod ID"));
        }
        paths::version(&request.version)?;
        dependencies::validate(&request.dependencies)?;
        let exclusions = request
            .exclusions
            .as_ref()
            .map(|patterns| super::exclusions::normalize(patterns.clone()))
            .transpose()?;
        if request.name.trim().is_empty() || request.name.len() > 120 {
            return Err(invalid("mod name must be 1–120 characters"));
        }
        let requested: HashMap<_, _> = request
            .destinations
            .iter()
            .map(|file| (file.path.clone(), file.clone()))
            .collect();
        if requested.len() != request.destinations.len()
            || requested.len() != inspection.files.len()
            || inspection
                .files
                .iter()
                .any(|file| !requested.contains_key(&file.path))
        {
            return Err(invalid(
                "the review must include every inspected file exactly once",
            ));
        }
        let mut destinations = HashSet::new();
        let mut files = Vec::new();
        for file in &inspection.files {
            let entry = requested.get(&file.path);
            if entry.is_some_and(|entry| entry.exclude && entry.destination.is_some()) {
                return Err(invalid(format!(
                    "{} cannot have both a destination and an exclusion",
                    file.path
                )));
            }
            let value = entry.and_then(|entry| entry.destination.as_ref());
            let destination = match value {
                Some(value) => Some(paths::relative(value)?),
                None => None,
            };
            let explicit = destination.is_some()
                && (file.auto_excluded
                    || file.destination.as_ref()
                        != entry.and_then(|entry| entry.destination.as_ref()));
            let exclusion_override = destination.is_some() && file.auto_excluded;
            let explicit_exclusion = entry.is_some_and(|entry| entry.exclude);
            if entry.is_some_and(|entry| entry.config_override == Some(true))
                && (paths::vise_runtime_data(&file.path)
                    || destination
                        .as_ref()
                        .is_some_and(|path| paths::vise_runtime_data(&path.to_string_lossy())))
            {
                return Err(invalid(format!(
                    "{} is VISE runtime data, not a configuration file",
                    file.path
                )));
            }
            if entry.is_some_and(|entry| entry.config_override == Some(true))
                && (paths::is_manifest(&file.path)
                    || destination
                        .as_ref()
                        .is_some_and(|path| paths::is_manifest(&path.to_string_lossy())))
            {
                return Err(invalid(format!(
                    "{} is a manifest, not a configuration file",
                    file.path
                )));
            }
            if let Some(destination) = &destination {
                let key = paths::key(destination);
                if !destinations.insert(key) {
                    return Err(invalid("multiple files map to the same game destination"));
                }
            } else if !file.metadata && !file.optional && !entry.is_some_and(|entry| entry.exclude)
            {
                return Err(invalid(format!(
                    "choose a game destination for {}",
                    file.path
                )));
            }
            let path = paths::relative(&file.path)?;
            let hash = hash(&root.join("payload").join(&path))?;
            if hash != file.sha256 {
                return Err(invalid(format!(
                    "the inspected file changed: {}",
                    file.path
                )));
            }
            files.push((
                file.clone(),
                destination,
                explicit,
                exclusion_override,
                explicit_exclusion,
                entry.and_then(|entry| entry.config_override),
            ));
        }
        if !files
            .iter()
            .any(|(_, destination, _, _, _, _)| destination.is_some())
        {
            return Err(invalid("at least one file must have a game destination"));
        }
        let mod_root = paths::mod_root(&connection, &staging, &request.id)?;
        let version_path = mod_root.join(&request.version);
        if version_path.exists() {
            return Err(invalid("that mod ID and version are already staged"));
        }
        let transaction = connection.transaction()?;
        if transaction
            .query_row(
                "SELECT 1 FROM mod_versions WHERE mod_id = ?1 AND version = ?2",
                params![request.id, request.version],
                |_| Ok(()),
            )
            .optional()?
            .is_some()
        {
            return Err(invalid("that mod ID and version are already staged"));
        }
        let known_mod = transaction
            .query_row("SELECT 1 FROM mods WHERE id=?1", [&request.id], |_| Ok(()))
            .optional()?
            .is_some();
        let active_profile = super::profiles::active_id(&transaction)?;
        let disabled_profiles = {
            let mut query = transaction.prepare("SELECT p.id FROM profiles p WHERE EXISTS (SELECT 1 FROM mod_versions v JOIN deployments d ON d.version_id=v.id AND d.profile_id=p.id WHERE v.mod_id=?1 AND d.status='disabled' AND v.id=(SELECT id FROM mod_versions WHERE mod_id=?1 ORDER BY imported_at DESC,id DESC LIMIT 1)) AND NOT EXISTS (SELECT 1 FROM mod_versions v JOIN deployments d ON d.version_id=v.id AND d.profile_id=p.id WHERE v.mod_id=?1 AND d.status='enabled')")?;
            query
                .query_map([&request.id], |row| row.get::<_, i64>(0))?
                .collect::<Result<Vec<_>, _>>()?
        };
        let stays_disabled = disabled_profiles.contains(&active_profile);
        if !known_mod && staging.join(&request.id).exists() {
            return Err(invalid(
                "the staging destination already exists and is not owned by this mod",
            ));
        }
        let relative_root = mod_root
            .strip_prefix(&staging)
            .map_err(|error| invalid(error.to_string()))?;
        let parts = relative_root
            .iter()
            .map(|part| {
                part.to_str()
                    .ok_or_else(|| invalid("invalid staging folder"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        managed_dir(&staging, &parts)?;
        fs::create_dir_all(
            version_path
                .parent()
                .ok_or_else(|| invalid("invalid version path"))?,
        )?;
        let temporary = tempfile::Builder::new()
            .prefix("stage-")
            .tempdir_in(
                version_path
                    .parent()
                    .ok_or_else(|| invalid("invalid version path"))?,
            )
            .map_err(|error| import_io(error, "prepare the version folder"))?;
        let payload = temporary.path().join("payload");
        fs::create_dir_all(&payload)?;
        if inspection.loader {
            fs::create_dir_all(payload.join("scripts/lib"))?;
        }
        for (file, _, _, _, _, _) in &files {
            let relative = paths::relative(&file.path)?;
            let target = payload.join(&relative);
            fs::create_dir_all(
                target
                    .parent()
                    .ok_or_else(|| invalid("invalid payload path"))?,
            )?;
            fs::copy(root.join("payload").join(&relative), &target)?;
            set_readonly(&target, true)?;
        }
        let archive = if inspection.source == SourceKind::Archive {
            let filename = paths::relative(&inspection.original_name)?;
            let path = temporary.path().join("source").join(filename);
            fs::create_dir_all(
                path.parent()
                    .ok_or_else(|| invalid("invalid archive path"))?,
            )?;
            fs::copy(root.join("source").join(&inspection.original_name), &path)?;
            set_readonly(&path, true)?;
            Some(format!("source/{}", inspection.original_name))
        } else {
            None
        };
        transaction.execute("INSERT INTO mods (id, name, source_type, source_reference, loader) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT(id) DO UPDATE SET name = excluded.name, loader = MAX(mods.loader, excluded.loader), source_reference = CASE WHEN mods.source_type='folder' AND excluded.source_type='folder' THEN excluded.source_reference ELSE mods.source_reference END", params![request.id, request.name, source_name(inspection.source), inspection.source_path, inspection.loader || request.id == "vise"])?;
        if let Some(url) = &source_url {
            transaction.execute(
                "UPDATE mods SET source_url=?1 WHERE id=?2",
                params![url, request.id],
            )?;
        }
        if let Some(repository) = &linked_repository {
            transaction.execute(
                "UPDATE mods SET repository=?1,source_url=NULL WHERE id=?2",
                params![repository, request.id],
            )?;
            transaction.execute("DELETE FROM update_cache WHERE mod_id=?1", [&request.id])?;
            transaction.execute("DELETE FROM update_checks WHERE mod_id=?1", [&request.id])?;
        }
        if let Some(exclusions) = exclusions {
            transaction.execute("DELETE FROM mod_exclusions WHERE mod_id=?1", [&request.id])?;
            for pattern in exclusions {
                transaction.execute(
                    "INSERT INTO mod_exclusions (mod_id,pattern) VALUES (?1,?2)",
                    params![request.id, pattern],
                )?;
            }
        }
        let payload_path = version_path
            .join("payload")
            .strip_prefix(&staging)
            .map_err(|error| invalid(error.to_string()))?
            .to_string_lossy()
            .replace('\\', "/");
        let version_id = transaction.query_row("INSERT INTO mod_versions (mod_id, version, payload_path, original_archive_path) VALUES (?1, ?2, ?3, ?4) RETURNING id", params![request.id, request.version, payload_path, archive], |row| row.get::<_, i64>(0))?;
        for profile in &disabled_profiles {
            transaction.execute("INSERT INTO deployments (profile_id,version_id,status) VALUES (?1,?2,'disabled') ON CONFLICT(profile_id,version_id) DO UPDATE SET status='disabled'", params![profile, version_id])?;
        }
        for dependency in &request.dependencies {
            transaction.execute("INSERT INTO version_dependencies (version_id, dependency_id, range, optional) VALUES (?1, ?2, ?3, ?4)", params![version_id, dependency.id, dependency.range,dependency.optional])?;
        }
        for (
            file,
            destination,
            explicit,
            exclusion_override,
            explicit_exclusion,
            config_override,
        ) in &files
        {
            let destination = destination
                .as_ref()
                .map(|path| path.to_string_lossy().replace('\\', "/"));
            let size = i64::try_from(file.size)
                .map_err(|error| import_io(error, "store the file size"))?;
            transaction.execute("INSERT INTO version_files (version_id, relative_path, destination, sha256, size_bytes, explicit_destination, exclusion_override, explicit_exclusion, config_override) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)", params![version_id, file.path, destination, file.sha256, size, explicit, exclusion_override, explicit_exclusion, config_override])?;
        }
        let added_at = transaction.query_row(
            "SELECT MIN(imported_at) FROM mod_versions WHERE mod_id=?1",
            [&request.id],
            |row| row.get::<_, String>(0),
        )?;
        transaction.execute("INSERT INTO history (profile_id, mod_id, action, detail) VALUES ((SELECT id FROM active_profile), ?1, 'mod_staged', ?2)", params![request.id, format!("Staged {} {}", request.name, request.version)])?;
        let temporary_path = temporary.keep();
        if let Err(error) = fs::rename(&temporary_path, &version_path) {
            remove_managed(&temporary_path)
                .map_err(|cleanup| import_io(cleanup, "clean the failed version folder"))?;
            return Err(import_io(error, "publish the version folder"));
        }
        if let Err(error) = super::staging_recovery::write_mod(&transaction, &request.id) {
            remove_managed(&version_path)
                .map_err(|cleanup| import_io(cleanup, "clean the failed version folder"))?;
            return Err(error);
        }
        if let Err(error) = transaction.commit() {
            remove_managed(&version_path)
                .map_err(|cleanup| import_io(cleanup, "clean the failed version folder"))?;
            return Err(error.into());
        }
        fs::remove_dir_all(root).map_err(|error| {
            import_io(
                error,
                "the mod was staged, but could not clean the completed import",
            )
        })?;
        if let Err(error) = remove_download(&staging, Path::new(&inspection.source_path)) {
            log::warn!("could not remove a staged download: {error}");
        }
        let loader = inspection.loader
            || request.id == "vise"
            || loader_id.as_deref() == Some(request.id.as_str());
        let repository = connection.query_row(
            "SELECT repository FROM mods WHERE id=?1",
            [&request.id],
            |row| row.get::<_, Option<String>>(0),
        )?;
        let repository = linked_repository.or(repository);
        Ok(CatalogMod {
            id: request.id,
            name: request.name,
            version: request.version,
            source: source_name(inspection.source).into(),
            status: if stays_disabled { "disabled" } else { "staged" }.into(),
            repository,
            source_url: saved_url,
            added_at,
            loader,
            settings_available: Some(request.destinations.iter().any(|file| {
                !file.exclude
                    && file.destination.as_deref().is_some_and(|destination| {
                        paths::config_for(destination, file.config_override)
                    })
            })),
            new_config_defaults: false,
        })
    }

    pub fn list_mods(&self) -> Result<Vec<CatalogMod>, CoreError> {
        self.list_mods_refreshed(false)
    }

    pub fn list_mods_refreshed(&self, refresh: bool) -> Result<Vec<CatalogMod>, CoreError> {
        let mut connection = self.connect()?;
        super::staging_recovery::sync(&mut connection, &self.recovery, refresh)?;
        Self::list_mods_connection(&connection)
    }

    pub(super) fn folder_mods_connection(
        connection: &rusqlite::Connection,
    ) -> Result<Vec<(String, String, i64, String)>, CoreError> {
        let mut query = connection.prepare(&format!("{VERSION_SELECTION} SELECT m.id, s.version, v.id, m.source_reference FROM mods m JOIN selected s ON s.mod_id=m.id JOIN mod_versions v ON v.mod_id=m.id AND v.version=s.version WHERE m.source_type='folder' AND m.source_reference IS NOT NULL AND trim(m.source_reference)<>'' ORDER BY m.id"))?;
        let rows = query.query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
    }

    pub(super) fn list_mods_connection(
        connection: &rusqlite::Connection,
    ) -> Result<Vec<CatalogMod>, CoreError> {
        let mut mods = Self::basic_mods_connection(connection)?;
        let enabled = mods
            .iter()
            .filter(|item| item.status == "enabled")
            .map(|item| item.id.clone())
            .collect::<Vec<_>>();
        let mut generated = None;
        let mut generated_failed = false;
        for mod_item in &mut mods {
            if mod_item.status == "enabled" && enabled.len() > 1 {
                let known = super::mod_settings::has_known_config(
                    connection,
                    &mod_item.id,
                    &mod_item.version,
                )?;
                if !known {
                    if generated.is_none() && !generated_failed {
                        let game: Option<String> = connection.query_row("SELECT game_path FROM profile_paths WHERE profile_id=(SELECT id FROM active_profile)", [], |row| row.get(0))?;
                        match game
                            .filter(|path| std::path::Path::new(path).is_dir())
                            .map(|path| {
                                super::mod_settings::generated_availability(
                                    connection,
                                    &enabled,
                                    std::path::Path::new(&path),
                                )
                            })
                            .transpose()
                        {
                            Ok(value) => generated = Some(value.unwrap_or_default()),
                            Err(error) => {
                                log::warn!("could not determine generated configurations: {error}");
                                generated_failed = true;
                            }
                        }
                    }
                    mod_item.settings_available = if generated_failed {
                        None
                    } else {
                        Some(generated.as_ref().is_some_and(|generated| {
                            generated.get(&mod_item.id).copied().unwrap_or(false)
                        }))
                    };
                } else {
                    mod_item.settings_available = Some(true);
                }
            } else {
                mod_item.settings_available = super::mod_settings::settings_available(
                    connection,
                    &mod_item.id,
                    &mod_item.version,
                    mod_item.status == "enabled",
                )?;
            }
            let deployed: bool = connection.query_row("SELECT EXISTS(SELECT 1 FROM deployments d JOIN mod_versions v ON v.id=d.version_id WHERE d.profile_id=(SELECT id FROM active_profile) AND v.mod_id=?1 AND d.status='enabled')", [&mod_item.id], |row| row.get(0))?;
            if deployed && mod_item.settings_available == Some(true) {
                match super::mod_settings::new_defaults(connection, &mod_item.id, &mod_item.version)
                {
                    Ok(value) => mod_item.new_config_defaults = value,
                    Err(error) => log::warn!(
                        "could not check configuration defaults for {}: {error}",
                        mod_item.id
                    ),
                }
            }
        }
        Ok(mods)
    }

    pub(super) fn basic_mods_connection(
        connection: &rusqlite::Connection,
    ) -> Result<Vec<CatalogMod>, CoreError> {
        let mut query = connection.prepare(&format!("{VERSION_SELECTION} SELECT m.id, m.name, s.version, m.source_type, CASE WHEN s.active_version IS NOT NULL AND (s.active_version=s.latest_version OR s.latest_disabled) THEN 'enabled' WHEN s.latest_disabled THEN 'disabled' ELSE 'staged' END, m.repository, (SELECT MIN(imported_at) FROM mod_versions WHERE mod_id=m.id), m.source_url, m.loader FROM mods m JOIN selected s ON s.mod_id=m.id ORDER BY m.name COLLATE NOCASE"))?;
        let rows = query.query_map([], |row| {
            Ok(CatalogMod {
                id: row.get(0)?,
                name: row.get(1)?,
                version: row.get(2)?,
                source: row.get(3)?,
                status: row.get(4)?,
                repository: row.get(5)?,
                added_at: row.get(6)?,
                source_url: row.get(7)?,
                loader: row.get(8)?,
                settings_available: None,
                new_config_defaults: false,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
    }

    pub fn import_decisions(
        &self,
        mod_id: String,
        requested_paths: Vec<String>,
    ) -> Result<HashMap<String, ImportDecision>, CoreError> {
        paths::id(&mod_id)?;
        let connection = self.connect()?;
        let mut versions = connection.prepare("SELECT v.id FROM mod_versions v LEFT JOIN deployments d ON d.version_id=v.id AND d.profile_id=(SELECT id FROM active_profile) WHERE v.mod_id=?1 ORDER BY CASE WHEN d.status='enabled' THEN 0 ELSE 1 END, v.imported_at DESC, v.id DESC")?;
        let version_ids = versions
            .query_map([&mod_id], |row| row.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(versions);
        let mut result: HashMap<String, ImportDecision> = HashMap::new();
        for version_id in version_ids {
            let mut query = connection.prepare("SELECT relative_path,destination,explicit_destination,exclusion_override,explicit_exclusion,config_override FROM version_files WHERE version_id=?1")?;
            let records = query
                .query_map([version_id], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, bool>(2)?,
                        row.get::<_, bool>(3)?,
                        row.get::<_, bool>(4)?,
                        row.get::<_, Option<bool>>(5)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            drop(query);
            for path in &requested_paths {
                if result
                    .get(path)
                    .is_some_and(|decision| decision.config_override.is_some())
                {
                    continue;
                }
                let matching = records
                    .iter()
                    .find(|(old, _, _, _, _, _)| old.eq_ignore_ascii_case(path))
                    .or_else(|| {
                        let suffix = runtime_suffix(path)?;
                        let old = records
                            .iter()
                            .filter(|(old, _, _, _, _, _)| {
                                runtime_suffix(old).as_deref() == Some(suffix.as_str())
                            })
                            .collect::<Vec<_>>();
                        let current = requested_paths
                            .iter()
                            .filter(|current| {
                                runtime_suffix(current).as_deref() == Some(suffix.as_str())
                            })
                            .count();
                        (old.len() == 1 && current == 1).then(|| old[0])
                    })
                    .or_else(|| {
                        let name = Path::new(path).file_name()?;
                        let old = records
                            .iter()
                            .filter(|(old, _, _, _, _, _)| {
                                Path::new(old)
                                    .file_name()
                                    .and_then(|value| value.to_str())
                                    .zip(name.to_str())
                                    .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
                            })
                            .collect::<Vec<_>>();
                        let current = requested_paths
                            .iter()
                            .filter(|current| {
                                Path::new(current)
                                    .file_name()
                                    .and_then(|value| value.to_str())
                                    .zip(name.to_str())
                                    .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
                            })
                            .count();
                        (old.len() == 1 && current == 1).then(|| old[0])
                    });
                if let Some((
                    old,
                    destination,
                    explicit,
                    override_exclusion,
                    excluded,
                    config_override,
                )) = matching
                {
                    let legacy_exclusion = destination.is_none()
                        && !paths::is_metadata(old)
                        && super::exclusions::automatic(old).is_none()
                        && Path::new(old)
                            .extension()
                            .and_then(|value| value.to_str())
                            .is_some_and(|value| {
                                ["asi", "dll", "luau", "ini", "json"]
                                    .iter()
                                    .any(|known| value.eq_ignore_ascii_case(known))
                            });
                    if result.contains_key(path) {
                        if config_override.is_some()
                            && let Some(decision) = result.get_mut(path)
                        {
                            decision.config_override = *config_override;
                        }
                    } else if *excluded
                        || legacy_exclusion
                        || (*explicit || *override_exclusion) && destination.is_some()
                        || config_override.is_some()
                    {
                        result.insert(
                            path.clone(),
                            ImportDecision {
                                destination: if *excluded || legacy_exclusion {
                                    None
                                } else {
                                    destination.clone()
                                },
                                exclude: *excluded || legacy_exclusion,
                                config_override: *config_override,
                            },
                        );
                    }
                }
            }
        }
        Ok(result)
    }

    /// Removes downloads and import reviews abandoned by an earlier session.
    pub fn clean_temporary(&self, max_age: Duration) -> Result<usize, CoreError> {
        let Some(staging) = self.settings()?.staging_path.map(PathBuf::from) else {
            return Ok(0);
        };
        let mut removed = 0;
        for folder in ["imports", "downloads"] {
            let folder = staging.join(".modmanager").join(folder);
            let regular = |path: &Path| {
                fs::symlink_metadata(path)
                    .is_ok_and(|metadata| metadata.is_dir() && !metadata.file_type().is_symlink())
            };
            if !regular(&folder) {
                continue;
            }
            for entry in fs::read_dir(&folder)? {
                let entry = entry?;
                let owned = entry.file_name().to_str().is_some_and(|name| {
                    Uuid::parse_str(name).is_ok() || name.starts_with("review-")
                });
                let expired = entry
                    .metadata()?
                    .modified()?
                    .elapsed()
                    .is_ok_and(|age| age >= max_age);
                if owned && expired && regular(&entry.path()) {
                    remove_managed(&entry.path())?;
                    removed += 1;
                }
            }
        }
        Ok(removed)
    }

    fn staging(&self) -> Result<PathBuf, CoreError> {
        let path = self
            .settings()?
            .staging_path
            .ok_or_else(|| invalid("choose a staging folder in Settings before importing"))?;
        Ok(PathBuf::from(path))
    }

    fn import_root(&self, token: &str) -> Result<PathBuf, CoreError> {
        if Uuid::parse_str(token).is_err() {
            return Err(CoreError::ImportNotFound(token.into()));
        }
        let root = self
            .staging()?
            .join(".modmanager")
            .join("imports")
            .join(token);
        if !root.is_dir() || fs::symlink_metadata(&root)?.file_type().is_symlink() {
            return Err(CoreError::ImportNotFound(token.into()));
        }
        Ok(root)
    }
}

/// The version keeps its own copy of the archive, so the download is redundant.
fn remove_download(staging: &Path, source: &Path) -> Result<(), CoreError> {
    let downloads = staging.join(".modmanager").join("downloads");
    let Some(folder) = source
        .parent()
        .filter(|folder| folder.parent() == Some(downloads.as_path()))
    else {
        return Ok(());
    };
    if folder.is_dir() {
        remove_managed(folder)?;
    }
    Ok(())
}

pub(super) fn loader_id(connection: &rusqlite::Connection) -> Result<Option<String>, CoreError> {
    connection
        .query_row("SELECT id FROM mods WHERE loader=1 LIMIT 1", [], |row| {
            row.get(0)
        })
        .optional()
        .map_err(CoreError::from)
}

pub(super) fn manual_source_url(url: Option<String>) -> Result<Option<String>, CoreError> {
    url.filter(|value| !value.trim().is_empty())
        .map(|value| {
            let value = value.trim();
            let parsed =
                url::Url::parse(value).map_err(|_| invalid("enter an HTTP or HTTPS source URL"))?;
            if !matches!(parsed.scheme(), "http" | "https")
                || parsed.host_str().is_none()
                || !parsed.username().is_empty()
                || parsed.password().is_some()
            {
                return Err(invalid(
                    "enter an HTTP or HTTPS source URL without credentials",
                ));
            }
            Ok(parsed.to_string())
        })
        .transpose()
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::InvalidImport(message.into())
}

fn runtime_suffix(path: &str) -> Option<String> {
    let parts = path.split('/').collect::<Vec<_>>();
    let index = parts.iter().position(|part| {
        ["plugins", "scripts", "profiles", "packages", "mods"]
            .iter()
            .any(|root| part.eq_ignore_ascii_case(root))
    })?;
    Some(parts[index..].join("/").to_ascii_lowercase())
}
fn import_io(error: impl std::fmt::Display, action: &str) -> CoreError {
    CoreError::ImportIo(format!("{action}: {error}"))
}
fn source_name(source: SourceKind) -> &'static str {
    match source {
        SourceKind::Archive => "archive",
        SourceKind::Folder => "folder",
        SourceKind::Standalone => "standalone",
    }
}
fn is_native(path: &str) -> bool {
    matches!(
        Path::new(path)
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("asi" | "dll")
    )
}

fn native_folder(path: &str) -> &'static str {
    if Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("dll"))
    {
        "mods"
    } else {
        "plugins"
    }
}

fn write_file(
    path: &Path,
    reader: &mut (impl Read + ?Sized),
    expected: u64,
) -> Result<(), CoreError> {
    fs::create_dir_all(path.parent().ok_or_else(|| invalid("invalid file path"))?)?;
    let mut output = File::create_new(path)?;
    let actual = std::io::copy(&mut reader.take(expected.saturating_add(1)), &mut output)?;
    if actual != expected {
        return Err(invalid(format!(
            "file size changed or exceeded its declared size: {}",
            path.display()
        )));
    }
    Ok(())
}

pub(super) fn extract(
    archive: &Path,
    destination: &Path,
    limits: &mut Limits,
) -> Result<(), CoreError> {
    match archive
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("7z") => return extract_seven(archive, destination, limits),
        Some("rar") => return extract_rar(archive, destination, limits),
        _ => {}
    }
    let mut zip = zip::ZipArchive::new(File::open(archive)?)?;
    let mut entries = HashSet::new();
    for index in 0..zip.len() {
        let mut file = zip.by_index(index)?;
        let name = file.name()?.replace('\\', "/");
        if file.unix_mode().is_some_and(|mode| {
            mode & 0o170000 != 0
                && mode & 0o170000 != 0o100000
                && !(file.is_dir() && mode & 0o170000 == 0o040000)
        }) {
            return Err(invalid(format!(
                "archive links and special files are not allowed: {name}"
            )));
        }
        let path = paths::relative(&name)?;
        if !entries.insert(paths::key(&path)) {
            return Err(invalid(format!("duplicate archive path: {name}")));
        }
        if file.is_dir() {
            limits.entry()?;
            continue;
        }
        let size = file.size();
        limits.add(size)?;
        write_file(&destination.join(path), &mut file, size)?;
    }
    Ok(())
}

fn archive_entry(
    name: &str,
    directory: bool,
    size: u64,
    limits: &mut Limits,
    entries: &mut HashSet<String>,
) -> Result<PathBuf, CoreError> {
    let name = name.replace('\\', "/");
    let path = paths::relative(&name)?;
    if !entries.insert(paths::key(&path)) {
        return Err(invalid(format!("duplicate archive path: {name}")));
    }
    if directory {
        limits.entry()?;
    } else {
        limits.add(size)?;
    }
    Ok(path)
}

fn extract_seven(archive: &Path, destination: &Path, limits: &mut Limits) -> Result<(), CoreError> {
    use sevenz_rust2::{ArchiveReader, Error, Password};
    let mut reader =
        ArchiveReader::new_with_memory_limit(File::open(archive)?, Password::empty(), 256 * 1024)
            .map_err(|error| invalid(format!("7z archive: {error}")))?;
    if reader.archive().files.len() > MAX_ENTRIES {
        return Err(invalid("import exceeds 10,000 entries"));
    }
    let mut entries = HashSet::new();
    let mut paths = Vec::new();
    for entry in &reader.archive().files {
        if entry.is_anti_item()
            || entry.windows_attributes() & 0x400 != 0
            || (entry.windows_attributes() >> 16) & 0o170000 != 0
                && !matches!(
                    (entry.windows_attributes() >> 16) & 0o170000,
                    0o100000 | 0o040000
                )
        {
            return Err(invalid(format!(
                "archive links and special files are not allowed: {}",
                entry.name()
            )));
        }
        paths.push(archive_entry(
            entry.name(),
            entry.is_directory(),
            entry.size(),
            limits,
            &mut entries,
        )?);
    }
    let mut index = 0;
    reader
        .for_each_entries(|entry, data| {
            let path = &paths[index];
            index += 1;
            if !entry.is_directory() {
                write_file(&destination.join(path), data, entry.size()).map_err(|error| {
                    Error::Io(std::io::Error::other(error.to_string()), "".into())
                })?;
            }
            Ok(true)
        })
        .map_err(|error| invalid(format!("7z archive: {error}")))?;
    Ok(())
}

fn extract_rar(archive: &Path, destination: &Path, limits: &mut Limits) -> Result<(), CoreError> {
    let archive_path = archive;
    let mut archive = unrar_ng::Archive::new(archive)
        .open_for_listing()
        .map_err(|error| invalid(format!("RAR archive: {error}")))?;
    let mut entries = HashSet::new();
    while let Some(entry) = archive
        .read_header()
        .map_err(|error| invalid(format!("RAR archive: {error}")))?
    {
        let header = entry.entry();
        if header.is_encrypted() || header.is_split() {
            return Err(invalid(
                "encrypted or multipart RAR archives are not supported",
            ));
        }
        if header.file_attr & 0x400 != 0
            || (header.file_attr & 0o170000) != 0
                && !matches!(header.file_attr & 0o170000, 0o100000 | 0o040000)
        {
            return Err(invalid(format!(
                "archive links and special files are not allowed: {}",
                header.filename.display()
            )));
        }
        archive_entry(
            &header.filename.to_string_lossy(),
            header.is_directory(),
            header.unpacked_size,
            limits,
            &mut entries,
        )?;
        archive = entry
            .skip()
            .map_err(|error| invalid(format!("RAR archive: {error}")))?;
    }
    let temporary = tempfile::tempdir_in(destination)?;
    let mut archive = unrar_ng::Archive::new(archive_path)
        .open_for_processing()
        .map_err(|error| invalid(format!("RAR archive: {error}")))?;
    while let Some(entry) = archive
        .read_header()
        .map_err(|error| invalid(format!("RAR archive: {error}")))?
    {
        let header = entry.entry();
        let path = paths::relative(&header.filename.to_string_lossy())?;
        if header.is_directory() {
            archive = entry
                .skip()
                .map_err(|error| invalid(format!("RAR archive: {error}")))?;
            continue;
        }
        let expected = header.unpacked_size;
        let filename = header.filename.clone();
        let temporary_file = temporary.path().join("entry");
        let next = entry
            .extract_to(&temporary_file)
            .map_err(|error| invalid(format!("RAR archive: {error}")))?;
        if fs::metadata(&temporary_file)?.len() != expected {
            return Err(invalid(format!(
                "file size changed or exceeded its declared size: {}",
                filename.display()
            )));
        }
        let target = destination.join(path);
        fs::create_dir_all(
            target
                .parent()
                .ok_or_else(|| invalid("invalid file path"))?,
        )?;
        fs::rename(&temporary_file, &target)?;
        archive = next;
    }
    Ok(())
}

fn copy_folder(source: &Path, destination: &Path, limits: &mut Limits) -> Result<(), CoreError> {
    let mut queue = vec![source.to_path_buf()];
    let mut names = HashSet::new();
    while let Some(current) = queue.pop() {
        for entry in fs::read_dir(&current)? {
            let entry = entry?;
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path)?;
            if metadata.file_type().is_symlink() {
                return Err(invalid(format!(
                    "symbolic links are not accepted: {}",
                    path.display()
                )));
            }
            let relative = path
                .strip_prefix(source)
                .map_err(|error| import_io(error, "resolve a folder entry"))?;
            let relative = paths::relative(&relative.to_string_lossy())?;
            if !names.insert(paths::key(&relative)) {
                return Err(invalid(format!(
                    "duplicate folder path: {}",
                    relative.display()
                )));
            }
            if metadata.is_dir() {
                limits.entry()?;
                queue.push(path);
            } else if metadata.is_file() {
                limits.add(metadata.len())?;
                write_file(
                    &destination.join(relative),
                    &mut File::open(path)?,
                    metadata.len(),
                )?;
            } else {
                return Err(invalid(format!(
                    "special files are not accepted: {}",
                    path.display()
                )));
            }
        }
    }
    Ok(())
}

pub(super) fn collect(root: &Path, current: &Path) -> Result<Vec<ImportFile>, CoreError> {
    let mut files = Vec::new();
    for entry in fs::read_dir(current)? {
        let entry = entry?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_type().is_symlink() {
            return Err(invalid(format!(
                "symbolic links are not accepted: {}",
                path.display()
            )));
        }
        if metadata.is_dir() {
            files.extend(collect(root, &path)?);
        } else if metadata.is_file() {
            let relative = path
                .strip_prefix(root)
                .map_err(|error| import_io(error, "resolve an import file"))?;
            let name = relative.to_string_lossy().replace('\\', "/");
            files.push(ImportFile {
                path: name.clone(),
                destination: None,
                suggested_destination: None,
                size: metadata.len(),
                sha256: hash(&path)?,
                metadata: paths::is_metadata(&name),
                optional: false,
                auto_excluded: false,
                automatic: false,
                exclusion_reason: None,
                config: false,
            });
        } else {
            return Err(invalid(format!(
                "special files are not accepted: {}",
                path.display()
            )));
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

fn loader_destination(path: &str) -> Option<String> {
    let mut parts = path.split('/').collect::<Vec<_>>();
    if parts.len() > 1
        && (parts[0]
            .to_ascii_lowercase()
            .starts_with("vise-runner-bundle-")
            || loader_archive(&format!("{}.zip", parts[0]))
            || (parts[0].eq_ignore_ascii_case("bin")
                && parts.get(1).is_some_and(|part| {
                    ["profiles", "plugins", "scripts"]
                        .iter()
                        .any(|known| part.eq_ignore_ascii_case(known))
                        || part.to_ascii_lowercase().ends_with(".dll")
                        || part.to_ascii_lowercase().ends_with(".ini")
                }))
            || (parts[0].eq_ignore_ascii_case("vise")
                && parts.get(1).is_some_and(|part| {
                    ["profiles", "plugins", "scripts"]
                        .iter()
                        .any(|known| part.eq_ignore_ascii_case(known))
                        || part.to_ascii_lowercase().ends_with(".dll")
                        || part.to_ascii_lowercase().ends_with(".ini")
                })))
    {
        parts.remove(0);
    }
    if parts
        .first()
        .is_some_and(|part| part.eq_ignore_ascii_case("scripts"))
        && parts
            .get(1)
            .is_some_and(|part| part.eq_ignore_ascii_case("lib"))
    {
        return Some(parts.join("/"));
    }
    if parts.iter().any(|part| {
        [
            "docs",
            "examples",
            "optional",
            "sdk",
            "tools",
            "source",
            "src",
            "build",
            "dist",
            ".disabled",
            "disabled",
            ".git",
            ".github",
            "__macosx",
        ]
        .iter()
        .any(|known| part.eq_ignore_ascii_case(known))
    }) {
        return None;
    }
    if parts.last().is_some_and(|name| {
        let name = name.to_ascii_lowercase();
        [
            ".pdb", ".lib", ".exp", ".map", ".log", ".bak", ".tmp", ".sha256", ".md", ".txt",
        ]
        .iter()
        .any(|extension| name.ends_with(extension))
            || name.starts_with("readme")
            || name.starts_with("license")
            || name.starts_with("changelog")
            || name == "thumbs.db"
            || name == ".ds_store"
    }) {
        return None;
    }
    if parts.len() == 1 {
        let name = parts[0].to_ascii_lowercase();
        return (name.ends_with(".dll") || name.ends_with(".ini")).then(|| parts.join("/"));
    }
    match parts
        .first()
        .map(|part| part.to_ascii_lowercase())
        .as_deref()
    {
        Some("profiles") => Some(parts.join("/")),
        Some("plugins") => Some(parts.join("/")),
        Some("scripts")
            if parts
                .get(1)
                .is_some_and(|part| part.eq_ignore_ascii_case("lib")) =>
        {
            Some(parts.join("/"))
        }
        Some("scripts") if parts.len() == 2 && parts[1].to_ascii_lowercase().ends_with(".luau") => {
            Some(parts.join("/"))
        }
        _ => None,
    }
}

fn loader_version(filename: &str) -> Option<String> {
    if let Some(name) = filename
        .strip_prefix("VISE-Runner-Bundle-")
        .or_else(|| filename.strip_prefix("vise-runner-bundle-"))
    {
        return name
            .strip_suffix("-windows-x64.zip")
            .or_else(|| name.strip_suffix("-windows-x64.vmod"))
            .map(str::to_owned);
    }
    let pattern = regex::Regex::new(
        r"(?i)^VISE[ _-]+v?(\d+(?:\.\d+)+(?:[-+][0-9a-z.-]+)?)[ _-]+for[ _-]+Windows\.zip$",
    )
    .ok()?;
    pattern
        .captures(filename)
        .and_then(|captures| captures.get(1))
        .map(|version| version.as_str().to_owned())
}

fn loader_archive(filename: &str) -> bool {
    filename
        .to_ascii_lowercase()
        .starts_with("vise-runner-bundle-")
        || regex::Regex::new(
            r"(?i)^VISE[ _-]+v?\d+(?:\.\d+)+(?:[-+][0-9a-z.-]+)?[ _-]+for[ _-]+Windows\.zip$",
        )
        .is_ok_and(|pattern| pattern.is_match(filename))
}

#[derive(Default)]
struct Identity {
    id: Option<String>,
    name: Option<String>,
    version: Option<String>,
}

fn generic_folder_name(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "release"
            | "releases"
            | "dist"
            | "mod"
            | "mods"
            | "build"
            | "output"
            | "out"
            | "bin"
            | "src"
            | "source"
            | "plugins"
            | "scripts"
            | "packages"
            | "package"
            | "target"
            | "temp"
            | "tmp"
            | "data"
            | "game"
            | "content"
            | "download"
            | "downloads"
    )
}

fn infer_identity(name: &str, folder: bool) -> Identity {
    // A folder name has no extension: "mod-1.2.0" must keep its last number.
    let stem = Path::new(name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|_| !folder)
        .unwrap_or(name);
    let lower = stem.to_ascii_lowercase();
    let stem = ["-windows-x64", "-win64", "-x64", "-release"]
        .iter()
        .find_map(|suffix| {
            lower
                .ends_with(suffix)
                .then(|| &stem[..stem.len() - suffix.len()])
        })
        .unwrap_or(stem);
    let pattern =
        regex::Regex::new(r"(?i)(?:^|[-_ ])v?(\d+\.\d+(?:\.\d+)?(?:[-+][0-9A-Za-z.-]+)?|\d+)$")
            .ok();
    let capture = pattern.as_ref().and_then(|pattern| pattern.captures(stem));
    let conventional_version = capture
        .as_ref()
        .and_then(|capture| capture.get(1))
        .map(|value| paths::without_package_suffix(value.as_str()).to_owned());
    let hyphenated =
        paths::hyphenated_filename_version(stem).filter(|(range, _)| range.end == stem.len());
    let version = hyphenated
        .as_ref()
        .map(|(_, version)| version.clone())
        .or(conventional_version);
    let base = if hyphenated.is_some()
        && capture.as_ref().is_none_or(|capture| {
            capture
                .get(1)
                .is_none_or(|value| !value.as_str().contains('.'))
        }) {
        hyphenated.as_ref().map(|(range, _)| range.clone())
    } else {
        capture
            .as_ref()
            .and_then(|capture| capture.get(0))
            .map(|value| value.range())
    }
    .map(|range| stem[..range.start].trim_end_matches(['-', '_', ' ']))
    .filter(|base| !base.is_empty())
    .unwrap_or(stem);
    let mut words = String::new();
    let chars = base.chars().collect::<Vec<_>>();
    for (index, character) in chars.iter().enumerate() {
        if character.is_alphanumeric() {
            if index > 0
                && character.is_uppercase()
                && (chars[index - 1].is_lowercase()
                    || chars[index - 1].is_ascii_digit()
                    || (chars[index - 1].is_uppercase()
                        && chars
                            .get(index + 1)
                            .is_some_and(|value| value.is_lowercase())))
            {
                words.push(' ');
            }

            words.push(*character);
        } else if !words.ends_with(' ') {
            words.push(' ');
        }
    }
    let words = words.split_whitespace().collect::<Vec<_>>();
    let id = words.join("-").to_lowercase();
    let name = words
        .iter()
        .map(|word| {
            if word.chars().all(char::is_uppercase) && word.len() <= 4 {
                word.to_string()
            } else {
                let mut chars = word.chars();
                chars
                    .next()
                    .map(|first| first.to_uppercase().to_string() + chars.as_str())
                    .unwrap_or_default()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    Identity {
        id: paths::id(&id).is_ok().then_some(id),
        name: (!name.is_empty()).then_some(name),
        version,
    }
}

pub(super) fn hash(path: &Path) -> Result<String, CoreError> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
    }

    Ok(hash_digest(&hash.finalize()))
}

pub(super) fn hash_bytes(data: &[u8]) -> String {
    hash_digest(&Sha256::digest(data))
}

fn hash_digest(digest: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut value = String::with_capacity(digest.len() * 2);
    for byte in digest {
        value.push(HEX[(byte >> 4) as usize] as char);
        value.push(HEX[(byte & 15) as usize] as char);
    }
    value
}

pub(super) fn managed_dir(root: &Path, parts: &[&str]) -> Result<(), CoreError> {
    let mut current = root.to_path_buf();
    for part in parts {
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(invalid(format!(
                    "manager folders cannot be symbolic links: {}",
                    current.display()
                )));
            }
            Ok(metadata) if !metadata.is_dir() => {
                return Err(invalid(format!(
                    "manager path is not a folder: {}",
                    current.display()
                )));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => fs::create_dir(&current)?,
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

pub(super) fn remove_managed(path: &Path) -> Result<(), CoreError> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() {
        return Err(invalid(format!(
            "managed path contains a symbolic link: {}",
            path.display()
        )));
    }
    if metadata.is_dir() {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            remove_managed(&entry.path())?;
        }
        fs::remove_dir(path)?;
    } else if path.exists() {
        set_readonly(path, false)?;
        fs::remove_file(path)?;
    }
    Ok(())
}

#[derive(Default, Deserialize)]
pub(super) struct Metadata {
    pub(super) id: Option<String>,
    pub(super) name: Option<String>,
    pub(super) version: Option<String>,
    #[serde(skip)]
    pub(super) dependencies: Vec<Dependency>,
    #[serde(rename = "dependencies")]
    raw_dependencies: Option<serde_json::Value>,
    depends: Option<serde_json::Value>,
    #[serde(alias = "minViseVersion")]
    min_vise_version: Option<String>,
    #[serde(alias = "maxViseVersion")]
    max_vise_version: Option<String>,
    #[serde(alias = "viseAbi", alias = "vise_abi", alias = "abi")]
    vise_abi: Option<String>,
    #[serde(alias = "exclude")]
    pub(super) exclusions: Option<Vec<String>>,
    #[serde(rename = "configFiles", alias = "config_files", alias = "configs")]
    pub(super) config_files: Option<Vec<String>>,
    pub(super) destinations: Option<HashMap<String, String>>,
    schema: Option<String>,
    #[serde(skip)]
    pub(super) warnings: Vec<String>,
    #[serde(skip)]
    found: bool,
    #[serde(skip)]
    package: Option<(String, String)>,
}

impl Metadata {
    fn fields(&self) -> Option<ModMetadata> {
        if !self.found {
            return None;
        }
        Some(ModMetadata {
            dependencies: (self.raw_dependencies.is_some()
                || self.depends.is_some()
                || self.min_vise_version.is_some()
                || self.max_vise_version.is_some()
                || self.package.is_some())
            .then(|| self.dependencies.clone()),
            exclusions: self.exclusions.clone(),
            config_files: self.config_files.clone(),
            destinations: self.destinations.clone(),
        })
    }
}

fn metadata_matches(pattern: &str, path: &str) -> bool {
    globset::GlobBuilder::new(pattern)
        .literal_separator(true)
        .case_insensitive(true)
        .build()
        .is_ok_and(|glob| glob.compile_matcher().is_match(path.replace('\\', "/")))
}

pub(super) fn read_metadata(root: &Path, files: &[ImportFile]) -> Result<Metadata, CoreError> {
    let mut found = files
        .iter()
        .filter(|file| file.metadata)
        .collect::<Vec<_>>();
    found.sort_by_key(|file| file.path.matches('/').count());
    let Some(first) = found.first() else {
        return Ok(Metadata::default());
    };
    let depth = first.path.matches('/').count();
    let mut candidates = found
        .into_iter()
        .filter(|file| file.path.matches('/').count() == depth)
        .collect::<Vec<_>>();
    let priority = |path: &str| match Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "vmod.json" => 0,
        "mod.json" => 1,
        "vise.mod.json" => 2,
        _ => 3,
    };
    candidates.sort_by_key(|file| priority(&file.path));
    let mut warnings = Vec::new();
    if candidates.len() > 1 {
        warnings.push(format!(
            "Multiple metadata files found; using {} first and ignoring ambiguous alternatives.",
            candidates[0].path
        ));
    }
    for file in candidates {
        match parse_metadata_files(root, file, files) {
            Ok(mut metadata) => {
                metadata.warnings.splice(0..0, warnings);
                return Ok(metadata);
            }
            Err(error) => {
                warnings.push(format!(
                    "{}: {error}; continuing without this metadata.",
                    file.path
                ));
                log::warn!("ignoring unusable mod metadata {}: {error}", file.path);
            }
        }
    }
    Ok(Metadata {
        warnings,
        ..Metadata::default()
    })
}

fn parse_metadata_files(
    root: &Path,
    first: &ImportFile,
    files: &[ImportFile],
) -> Result<Metadata, CoreError> {
    let contents = fs::read(root.join(paths::relative(&first.path)?))?;
    let script_manifest = first.path.to_ascii_lowercase().ends_with("mods.json");
    let mut metadata: Metadata = if script_manifest {
        let value: serde_json::Value = serde_json::from_slice(&contents)
            .map_err(|error| invalid(format!("invalid {}: {error}", first.path)))?;
        if !value.is_object() {
            return Err(invalid(format!(
                "invalid {}: expected a script mod object or a mods array",
                first.path
            )));
        }
        let mut warnings = Vec::new();
        if let Some(entries) = value.get("mods") {
            if !entries.is_array() {
                return Err(invalid(format!(
                    "invalid {}: mods must be an array",
                    first.path
                )));
            }
            let mods: Vec<serde_json::Value> = serde_json::from_value(entries.clone())
                .map_err(|error| invalid(format!("invalid {}: {error}", first.path)))?;
            if mods.is_empty() {
                return Err(invalid(format!("invalid {}: mods is empty", first.path)));
            }
            let mut matching = Vec::new();
            let mut valid = Vec::new();
            for (index, entry) in mods.iter().enumerate() {
                if !entry.is_object() {
                    warnings.push(format!(
                        "{}: mods[{index}] is not an object; skipped.",
                        first.path
                    ));
                    continue;
                }
                let id = entry.get("id").and_then(serde_json::Value::as_str);
                let file = entry
                    .get("file")
                    .or_else(|| entry.get("entry"))
                    .and_then(serde_json::Value::as_str);
                if id.is_none() && file.is_none() {
                    warnings.push(format!(
                        "{}: mods[{index}] needs an id or file; skipped.",
                        first.path
                    ));
                    continue;
                }
                if let Some(id) = id
                    && paths::id(id).is_err()
                {
                    warnings.push(format!(
                        "{}: invalid id in mods[{index}]; skipped.",
                        first.path
                    ));
                    continue;
                }
                if let Some(file) = file
                    && paths::relative(file).is_err()
                {
                    warnings.push(format!(
                        "{}: unsafe file in mods[{index}]; skipped.",
                        first.path
                    ));
                    continue;
                }
                valid.push(entry.clone());
                let parent = Path::new(&first.path).parent().unwrap_or(Path::new(""));
                let runtime = |name: &str| {
                    let Ok(path) = paths::relative(name) else {
                        return false;
                    };
                    let target = parent.join(&path);
                    let exact = files.iter().any(|file| {
                        paths::relative(&file.path)
                            .ok()
                            .is_some_and(|candidate| candidate == target)
                            && target
                                .extension()
                                .and_then(|extension| extension.to_str())
                                .is_some_and(|extension| {
                                    ["luau", "lua", "asi", "dll", "so"]
                                        .iter()
                                        .any(|script| extension.eq_ignore_ascii_case(script))
                                })
                    });
                    exact
                        || (path.components().count() == 1
                            && files
                                .iter()
                                .filter(|file| {
                                    let candidate = Path::new(&file.path);
                                    candidate
                                        .file_name()
                                        .and_then(|name| name.to_str())
                                        .is_some_and(|name| {
                                            paths::mod_name_key(name)
                                                == paths::mod_name_key(&path.to_string_lossy())
                                        })
                                })
                                .count()
                                == 1)
                };
                if file.is_some_and(runtime)
                    || id.is_some_and(|id| {
                        ["luau", "lua", "asi", "dll", "so"]
                            .iter()
                            .any(|extension| runtime(&format!("{id}.{extension}")))
                    })
                {
                    matching.push(entry.clone());
                }
            }
            let selected = if matching.len() == 1 {
                Some(matching[0].clone())
            } else if valid.len() == 1 {
                Some(valid[0].clone())
            } else {
                None
            };
            if selected.is_none() {
                warnings.push(format!("{}: {} matching entries; no entry was selected automatically. Confirm the mod identity in review.",first.path,matching.len()));
            }
            let mut parsed: Metadata = serde_json::from_value(selected.unwrap_or(value.clone()))
                .map_err(|error| invalid(format!("invalid {}: {error}", first.path)))?;
            parsed.warnings = warnings;
            parsed
        } else {
            serde_json::from_value(value)
                .map_err(|error| invalid(format!("invalid {}: {error}", first.path)))?
        }
    } else {
        serde_json::from_slice(&contents)
            .map_err(|error| invalid(format!("invalid {}: {error}", first.path)))?
    };
    metadata.found = true;
    if let Some(id) = &metadata.id
        && paths::id(id).is_err()
    {
        metadata.warnings.push(format!(
            "{}: invalid mod ID ignored; confirm it in review.",
            first.path
        ));
        metadata.id = None;
    }
    if let Some(version) = &metadata.version
        && paths::version(version).is_err()
    {
        metadata.warnings.push(format!(
            "{}: invalid version ignored; confirm it in review.",
            first.path
        ));
        metadata.version = None;
    }
    if let Some(patterns) = &metadata.exclusions {
        metadata.exclusions = match super::exclusions::normalize(patterns.clone()) {
            Ok(patterns) => Some(patterns),
            Err(error) => {
                metadata
                    .warnings
                    .push(format!("{}: exclusions ignored ({error}).", first.path));
                None
            }
        };
    }
    if let Some(patterns) = &metadata.config_files {
        metadata.config_files = match super::exclusions::normalize(patterns.clone()) {
            Ok(patterns) => Some(patterns),
            Err(error) => {
                metadata.warnings.push(format!(
                    "{}: configuration patterns ignored ({error}).",
                    first.path
                ));
                None
            }
        };
    }
    if let Some(destinations) = &mut metadata.destinations {
        let mut invalid = Vec::new();
        for (path, destination) in destinations.iter() {
            if paths::relative(path).is_err() || paths::relative(destination).is_err() {
                invalid.push(path.clone());
            }
        }
        for path in invalid {
            destinations.remove(&path);
            metadata.warnings.push(format!(
                "{}: unsafe destination for {path} ignored.",
                first.path
            ));
        }
    }
    if let Some(value) = metadata
        .raw_dependencies
        .as_ref()
        .or(metadata.depends.as_ref())
    {
        match dependencies::parse_metadata(value) {
            Ok(dependencies) => metadata.dependencies = dependencies,
            Err(error) => {
                metadata
                    .warnings
                    .push(format!("{}: dependencies ignored ({error}).", first.path));
                metadata.raw_dependencies = None;
                metadata.depends = None;
            }
        }
    }
    if let Some(bounds) = dependencies::bounds(
        metadata
            .min_vise_version
            .as_deref()
            .map(|value| value.trim().trim_start_matches(['v', 'V'])),
        metadata
            .max_vise_version
            .as_deref()
            .map(|value| value.trim().trim_start_matches(['v', 'V'])),
    ) {
        if let Some(existing) = metadata
            .dependencies
            .iter_mut()
            .find(|dependency| dependency.id.eq_ignore_ascii_case("vise"))
        {
            existing.id = "vise".into();
            existing.range = Some(
                existing
                    .range
                    .as_ref()
                    .filter(|range| !range.is_empty())
                    .map_or_else(|| bounds.clone(), |range| format!("{range}, {bounds}")),
            );
        } else {
            metadata.dependencies.push(Dependency {
                id: "vise".into(),
                range: Some(bounds),
                optional: false,
            });
        }
        if let Err(error) = dependencies::validate(&metadata.dependencies) {
            metadata.warnings.push(format!(
                "{}: dependency bounds ignored ({error}).",
                first.path
            ));
            metadata.dependencies.clear();
            metadata.raw_dependencies = None;
            metadata.depends = None;
            metadata.min_vise_version = None;
            metadata.max_vise_version = None;
        }
    }
    if let Some(abi) = metadata
        .vise_abi
        .as_deref()
        .and_then(dependencies::abi_version)
        && !metadata
            .dependencies
            .iter()
            .any(|dependency| dependency.id.eq_ignore_ascii_case("vise"))
    {
        metadata.dependencies.push(Dependency {
            id: "vise".into(),
            range: Some(format!(">={abi}")),
            optional: false,
        });
    }
    let package_manifest = Path::new(&first.path)
        .file_name()
        .and_then(|name| name.to_str())
        == Some("vise.mod.json")
        || metadata
            .schema
            .as_deref()
            .is_some_and(|schema| schema.to_ascii_lowercase().starts_with("vise.mod_package"));
    if package_manifest && let Some(id) = &metadata.id {
        if matches!(id.as_str(), "lib" | "examples") {
            metadata.warnings.push(format!(
                "{}: VISE package ID {id} is reserved; using normal file destinations.",
                first.path
            ));
            return Ok(metadata);
        }
        let parent = Path::new(&first.path)
            .parent()
            .and_then(|parent| parent.to_str())
            .unwrap_or_default()
            .replace('\\', "/");
        let prefix = if parent.is_empty() {
            String::new()
        } else {
            format!("{parent}/")
        };
        metadata.package = Some((prefix, id.clone()));
        if !metadata
            .dependencies
            .iter()
            .any(|dependency| dependency.id.eq_ignore_ascii_case("vise"))
        {
            metadata.dependencies.push(Dependency {
                id: "vise".into(),
                range: None,
                optional: false,
            });
        }
    }
    Ok(metadata)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::write::SimpleFileOptions;

    use super::*;
    use crate::core::catalog::catalog_path;
    use crate::core::settings::Settings;

    #[test]
    fn classifies_dropped_folders_archives_and_native_files_without_guessing_extensions() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("mod.v1");
        fs::create_dir(&folder).unwrap();
        assert!(matches!(
            classify_path(folder.to_str().unwrap()).unwrap(),
            SourceKind::Folder
        ));
        for (name, expected) in [
            ("mod.zip", SourceKind::Archive),
            ("mod.vmod", SourceKind::Archive),
            ("mod.asi", SourceKind::Standalone),
            ("mod.dll", SourceKind::Standalone),
        ] {
            let path = root.path().join(name);
            fs::write(&path, b"mod").unwrap();
            assert!(matches!(
                (classify_path(path.to_str().unwrap()).unwrap(), expected),
                (SourceKind::Archive, SourceKind::Archive)
                    | (SourceKind::Standalone, SourceKind::Standalone)
            ));
        }
        let unsupported = root.path().join("notes.txt");
        fs::write(&unsupported, b"notes").unwrap();
        assert!(classify_path(unsupported.to_str().unwrap()).is_err());
        assert!(classify_path(root.path().join("missing").to_str().unwrap()).is_err());
    }

    fn setup() -> (tempfile::TempDir, Catalog, PathBuf, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let staging = root.path().join("staging");
        let game = root.path().join("game");
        fs::create_dir(&staging).unwrap();
        fs::create_dir(&game).unwrap();
        let catalog = Catalog::new(catalog_path(&root.path().join("data")));
        catalog
            .save_settings(Settings {
                staging_path: Some(staging.to_str().unwrap().into()),
                game_path: Some(game.to_str().unwrap().into()),
            })
            .unwrap();
        (root, catalog, staging, game)
    }

    #[test]
    fn updating_a_disabled_mod_keeps_the_new_version_disabled_in_its_profile() {
        let (root, catalog, _, _) = setup();
        let source = root.path().join("source");
        fs::create_dir_all(source.join("plugins")).unwrap();
        fs::write(source.join("plugins/sample.asi"), b"mod").unwrap();
        for version in ["1", "2"] {
            let inspection = catalog
                .inspect_import(source.to_string_lossy().into(), SourceKind::Folder)
                .unwrap();
            let staged = catalog
                .stage_import(request(&inspection, "sample", "Sample", version))
                .unwrap();
            assert_eq!(
                staged.status,
                if version == "1" { "staged" } else { "disabled" }
            );
            if version == "1" {
                catalog.disable_mod("sample".into(), false).unwrap();
                assert_eq!(catalog.list_mods().unwrap()[0].status, "disabled");
            }
        }
        let mods = catalog.list_mods().unwrap();
        assert_eq!(mods[0].version, "2");
        assert_eq!(mods[0].status, "disabled");
        let connection = catalog.connect().unwrap();
        let disabled: i64 = connection.query_row("SELECT COUNT(*) FROM deployments d JOIN mod_versions v ON v.id=d.version_id WHERE v.mod_id='sample' AND d.status='disabled'", [], |row| row.get(0)).unwrap();
        assert_eq!(disabled, 2);
    }

    fn archive(path: &Path, entries: &[(&str, &[u8])]) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, contents) in entries {
            zip.start_file(
                *name,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(contents).unwrap();
        }
        zip.finish().unwrap();
    }

    fn seven_archive(path: &Path, name: &str) {
        use sevenz_rust2::{ArchiveEntry, ArchiveWriter};
        let mut writer = ArchiveWriter::new(File::create(path).unwrap()).unwrap();
        let data = b"mod";
        writer
            .push_archive_entry(ArchiveEntry::new_file(name), Some(data.as_slice()))
            .unwrap();
        writer.finish().unwrap();
    }

    fn rar_archive(path: &Path, name: &str, content: &[u8]) {
        fn crc(data: &[u8]) -> u32 {
            let mut crc = !0u32;
            for byte in data {
                crc ^= u32::from(*byte);
                for _ in 0..8 {
                    crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
                }
            }
            !crc
        }
        fn header(kind: u8, flags: u16, body: &[u8]) -> Vec<u8> {
            let mut data = vec![kind];
            data.extend(flags.to_le_bytes());
            data.extend(((7 + body.len()) as u16).to_le_bytes());
            data.extend(body);
            let mut result = (crc(&data) as u16).to_le_bytes().to_vec();
            result.extend(data);
            result
        }
        let mut data = b"Rar!\x1a\x07\x00".to_vec();
        data.extend(header(0x73, 0, &[0; 6]));
        let mut body = Vec::new();
        body.extend((content.len() as u32).to_le_bytes());
        body.extend((content.len() as u32).to_le_bytes());
        body.push(3);
        body.extend(crc(content).to_le_bytes());
        body.extend([0; 4]);
        body.push(20);
        body.push(0x30);
        body.extend((name.len() as u16).to_le_bytes());
        body.extend(0x20u32.to_le_bytes());
        body.extend(name.as_bytes());
        data.extend(header(0x74, 0x8000, &body));
        data.extend(content);
        data.extend(header(0x7b, 0, &[]));
        fs::write(path, data).unwrap();
    }

    #[test]
    fn imports_rar_and_rejects_traversal() {
        let (root, catalog, _, _) = setup();
        let source = root.path().join("sample.rar");
        rar_archive(&source, "plugins/a.asi", b"mod");
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Archive)
            .unwrap();
        assert!(
            inspection
                .files
                .iter()
                .any(|file| file.path == "plugins/a.asi")
        );
        let bad = root.path().join("bad.rar");
        rar_archive(&bad, "../escape.asi", b"mod");
        assert!(
            catalog
                .inspect_import(bad.to_str().unwrap().into(), SourceKind::Archive)
                .unwrap_err()
                .to_string()
                .contains("unsafe")
        );
    }

    #[test]
    fn imports_seven_zip_and_rejects_unsafe_entries() {
        let (root, catalog, _, _) = setup();
        let source = root.path().join("sample.7z");
        seven_archive(&source, "plugins/a.asi");
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Archive)
            .unwrap();
        assert!(
            inspection
                .files
                .iter()
                .any(|file| file.path == "plugins/a.asi")
        );
        let bad = root.path().join("bad.7z");
        seven_archive(&bad, "../escape.asi");
        assert!(
            catalog
                .inspect_import(bad.to_str().unwrap().into(), SourceKind::Archive)
                .unwrap_err()
                .to_string()
                .contains("unsafe")
        );
    }

    fn request(inspection: &Inspection, id: &str, name: &str, version: &str) -> StageRequest {
        StageRequest {
            token: inspection.token.clone(),
            id: id.into(),
            name: name.into(),
            version: version.into(),
            dependencies: inspection.dependencies.clone(),
            exclusions: None,
            source_url: None,
            destinations: inspection
                .files
                .iter()
                .map(|file| Destination {
                    path: file.path.clone(),
                    destination: file.destination.clone(),
                    exclude: false,
                    config_override: None,
                })
                .collect(),
        }
    }

    #[test]
    fn inspects_and_stages_a_wrapped_archive_with_metadata_and_retains_the_original() {
        let (root, catalog, staging, game) = setup();
        let source = root.path().join("sample.zip");
        archive(
            &source,
            &[
                (
                    "wrapper/vmod.json",
                    br#"{"id":"sample","name":"Sample","version":"1.0.0"}"#,
                ),
                ("wrapper/plugins/sample.asi", b"binary"),
            ],
        );
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Archive)
            .unwrap();
        assert_eq!(inspection.id.as_deref(), Some("sample"));
        assert_eq!(
            inspection
                .files
                .iter()
                .find(|file| file.path.ends_with("sample.asi"))
                .unwrap()
                .destination
                .as_deref(),
            Some("plugins/sample.asi")
        );
        let staged = catalog
            .stage_import(request(&inspection, "sample", "Sample", "1.0.0"))
            .unwrap();
        assert_eq!(staged.id, "sample");
        assert_eq!(catalog.list_mods().unwrap().len(), 1);
        assert!(!staged.added_at.is_empty());
        assert_eq!(catalog.list_mods().unwrap()[0].added_at, staged.added_at);
        assert_eq!(
            fs::read(staging.join("sample/1.0.0/source/sample.zip")).unwrap(),
            fs::read(source).unwrap()
        );
        assert_eq!(
            fs::read(staging.join("sample/1.0.0/payload/wrapper/plugins/sample.asi")).unwrap(),
            b"binary"
        );
        assert!(
            fs::metadata(staging.join("sample/1.0.0/payload/wrapper/plugins/sample.asi"))
                .unwrap()
                .permissions()
                .readonly()
        );
        assert_eq!(fs::read_dir(game).unwrap().count(), 0);
        assert!(
            catalog
                .stage_import(request(&inspection, "sample", "Sample", "1.0.0"))
                .is_err()
        );
    }

    #[test]
    fn asi_mods_move_with_assets_but_dll_packages_keep_their_layout() {
        let (root, catalog, _, _) = setup();
        let source = root.path().join("sounds.zip");
        archive(
            &source,
            &[
                ("mods/sounds.asi", b"asi"),
                ("mods/audio/shot.wav", b"audio"),
                ("mods/config.ini", b"config"),
            ],
        );
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Archive)
            .unwrap();
        assert_eq!(
            inspection
                .files
                .iter()
                .find(|file| file.path.ends_with("sounds.asi"))
                .unwrap()
                .destination
                .as_deref(),
            Some("plugins/sounds.asi")
        );
        assert_eq!(
            inspection
                .files
                .iter()
                .find(|file| file.path.ends_with("shot.wav"))
                .unwrap()
                .destination
                .as_deref(),
            Some("plugins/audio/shot.wav")
        );
        let mixed = root.path().join("mixed.zip");
        archive(
            &mixed,
            &[
                ("mods/sounds.asi", b"asi"),
                ("mods/audio/shot.wav", b"audio"),
                ("mods/helper.dll", b"dll"),
            ],
        );
        let inspection = catalog
            .inspect_import(mixed.to_str().unwrap().into(), SourceKind::Archive)
            .unwrap();
        assert_eq!(
            inspection
                .files
                .iter()
                .find(|file| file.path.ends_with("sounds.asi"))
                .unwrap()
                .destination
                .as_deref(),
            Some("mods/sounds.asi")
        );
        assert_eq!(
            inspection
                .files
                .iter()
                .find(|file| file.path.ends_with("shot.wav"))
                .unwrap()
                .destination
                .as_deref(),
            Some("mods/audio/shot.wav")
        );
        let wrapped = root.path().join("wrapped.zip");
        archive(
            &wrapped,
            &[
                (
                    "GTA6-Ultimate-Realistic-Gun-Sounds-v1.0/mods/BGS - Better Gun Sounds.asi",
                    b"asi",
                ),
                (
                    "GTA6-Ultimate-Realistic-Gun-Sounds-v1.0/mods/BGS - Better Gun Sounds/sons/shot.wav",
                    b"audio",
                ),
            ],
        );
        let inspection = catalog
            .inspect_import(wrapped.to_str().unwrap().into(), SourceKind::Archive)
            .unwrap();
        assert_eq!(
            inspection
                .files
                .iter()
                .find(|file| file.path.ends_with(".asi"))
                .unwrap()
                .destination
                .as_deref(),
            Some("plugins/BGS - Better Gun Sounds.asi")
        );
        assert_eq!(
            inspection
                .files
                .iter()
                .find(|file| file.path.ends_with(".wav"))
                .unwrap()
                .destination
                .as_deref(),
            Some("plugins/BGS - Better Gun Sounds/sons/shot.wav")
        );
    }

    #[test]
    fn root_runtime_files_infer_destinations_for_sibling_assets() {
        let (root, catalog, _, _) = setup();
        let source = root.path().join("HelpMe-1.1.0.zip");
        archive(
            &source,
            &[
                ("helpme.luau", b"script"),
                ("helpme/answer.opus", b"audio"),
                ("helpme/bye.opus", b"audio"),
                ("docs/readme.md", b"docs"),
            ],
        );
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Archive)
            .unwrap();
        for (path, destination) in [
            ("helpme.luau", "scripts/helpme.luau"),
            ("helpme/answer.opus", "scripts/helpme/answer.opus"),
            ("helpme/bye.opus", "scripts/helpme/bye.opus"),
        ] {
            assert_eq!(
                inspection
                    .files
                    .iter()
                    .find(|file| file.path == path)
                    .unwrap()
                    .destination
                    .as_deref(),
                Some(destination)
            );
        }
        assert!(
            inspection
                .files
                .iter()
                .find(|file| file.path == "docs/readme.md")
                .unwrap()
                .auto_excluded
        );

        let wrapped = root.path().join("wrapped.zip");
        archive(
            &wrapped,
            &[
                ("HelpMe-1.1.0/helpme.luau", b"script"),
                ("HelpMe-1.1.0/helpme/answer.opus", b"audio"),
            ],
        );
        let inspection = catalog
            .inspect_import(wrapped.to_str().unwrap().into(), SourceKind::Archive)
            .unwrap();
        assert_eq!(
            inspection
                .files
                .iter()
                .find(|file| file.path.ends_with("answer.opus"))
                .unwrap()
                .destination
                .as_deref(),
            Some("scripts/helpme/answer.opus")
        );
    }

    #[test]
    fn addon_pack_files_default_to_game_mods_even_with_asi_plugins() {
        let (root, catalog, _, _) = setup();
        let source = root.path().join("packs.zip");
        archive(
            &source,
            &[
                ("addon-packs/First/data.bin", b"data"),
                ("wrapper/mods/addon-packs/Second/data.bin", b"data"),
                ("mods/addon-packs/Third/plugin.asi", b"asi"),
                ("mods/regular.asi", b"asi"),
                ("mods/regular-data.bin", b"data"),
            ],
        );
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Archive)
            .unwrap();
        for (path, destination) in [
            (
                "addon-packs/First/data.bin",
                "mods/addon-packs/First/data.bin",
            ),
            (
                "wrapper/mods/addon-packs/Second/data.bin",
                "mods/addon-packs/Second/data.bin",
            ),
            (
                "mods/addon-packs/Third/plugin.asi",
                "mods/addon-packs/Third/plugin.asi",
            ),
            ("mods/regular.asi", "plugins/regular.asi"),
            ("mods/regular-data.bin", "plugins/regular-data.bin"),
        ] {
            assert_eq!(
                inspection
                    .files
                    .iter()
                    .find(|file| file.path == path)
                    .unwrap()
                    .destination
                    .as_deref(),
                Some(destination),
                "{path}"
            );
        }
        let only_pack = root.path().join("only-pack.zip");
        archive(
            &only_pack,
            &[
                ("mods/addon-packs/Third/plugin.asi", b"asi"),
                ("mods/regular-data.bin", b"data"),
            ],
        );
        let inspection = catalog
            .inspect_import(only_pack.to_str().unwrap().into(), SourceKind::Archive)
            .unwrap();
        assert_eq!(
            inspection
                .files
                .iter()
                .find(|file| file.path == "mods/regular-data.bin")
                .unwrap()
                .destination
                .as_deref(),
            Some("mods/regular-data.bin")
        );
    }

    #[test]
    fn rereads_metadata_dependencies_exclusions_destinations_and_config_files() {
        let (root, catalog, _, _) = setup();
        let source = root.path().join("metadata.zip");
        archive(&source, &[
            ("vmod.json", br#"{"id":"sample","name":"Sample","version":"1.0.0","dependencies":{"base":">=1.0.0"},"exclusions":["docs/**"],"configFiles":["plugins/data.bin"],"destinations":{"plugins/data.bin":"plugins/custom.bin"}}"#),
            ("plugins/data.bin", b"data"),
            ("docs/readme.txt", b"docs"),
        ]);
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Archive)
            .unwrap();
        let metadata = inspection.metadata.clone().unwrap();
        assert_eq!(metadata.dependencies.unwrap()[0].id, "base");
        assert_eq!(metadata.exclusions.unwrap(), ["docs/**"]);
        assert_eq!(
            metadata.destinations.unwrap()["plugins/data.bin"],
            "plugins/custom.bin"
        );
        let file = inspection
            .files
            .iter()
            .find(|file| file.path == "plugins/data.bin")
            .unwrap();
        assert!(file.config);
        assert_eq!(file.destination.as_deref(), Some("plugins/custom.bin"));
        assert!(
            inspection
                .files
                .iter()
                .find(|file| file.path == "docs/readme.txt")
                .unwrap()
                .auto_excluded
        );
        let mut request = request(&inspection, "sample", "Sample", "1.0.0");
        request.exclusions = Some(vec!["docs/**".into()]);
        catalog.stage_import(request).unwrap();
        assert_eq!(
            catalog
                .exclusions(Some("sample".into()))
                .unwrap()
                .mod_patterns,
            ["docs/**"]
        );
    }

    #[test]
    fn parses_vise_bounds_as_dependencies_and_merges_explicit_ranges() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("sample.zip");
        let mut archive = zip::ZipWriter::new(fs::File::create(&source).unwrap());
        archive
            .start_file("vmod.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        archive.write_all(br#"{"id":"sample","version":"1.0.0","min_vise_version":"1.2.0","max_vise_version":"2.0.0","dependencies":{"vise":">=1.5.0","other":">=1.0.0"}}"#).unwrap();
        archive
            .start_file(
                "plugins/sample.asi",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
        archive.write_all(b"sample").unwrap();
        archive.finish().unwrap();
        let catalog = Catalog::new(catalog_path(&root.path().join("data")));
        fs::create_dir(root.path().join("staging")).unwrap();
        catalog
            .save_settings(Settings {
                staging_path: Some(root.path().join("staging").to_string_lossy().into()),
                game_path: None,
            })
            .unwrap();
        let inspection = catalog
            .inspect_import(source.to_string_lossy().into(), SourceKind::Archive)
            .unwrap();
        let dependencies = inspection.metadata.unwrap().dependencies.unwrap();
        assert_eq!(
            dependencies
                .iter()
                .find(|item| item.id == "vise")
                .unwrap()
                .range
                .as_deref(),
            Some(">=1.5.0, >=1.2.0, <=2.0.0")
        );
        assert!(dependencies.iter().any(|item| item.id == "other"));
        assert_eq!(
            loader_version("VISE v2.0.0 for Windows.zip").as_deref(),
            Some("2.0.0")
        );
        assert!(loader_archive("VISE v2.0.0 for Windows.zip"));
    }

    #[test]
    fn automatic_documentation_and_scripts_are_marked_but_assets_and_manifest_overrides_are_not() {
        let (root, catalog, _, _) = setup();
        let source = root.path().join("assets.zip");
        archive(&source, &[
            ("vmod.json", br#"{"id":"sample","version":"1","destinations":{"docs/custom.txt":"plugins/custom.txt"}}"#),
            ("install.cmd", b"install"),
            ("docs/readme.md", b"readme"),
            ("docs/logo.png", b"image"),
            ("docs/custom.txt", b"explicit"),
        ]);
        let inspection = catalog
            .inspect_import(source.to_string_lossy().into(), SourceKind::Archive)
            .unwrap();
        let find = |path: &str| {
            inspection
                .files
                .iter()
                .find(|file| file.path == path)
                .unwrap()
        };
        assert!(find("install.cmd").automatic && find("install.cmd").auto_excluded);
        assert!(find("docs/readme.md").automatic);
        assert!(!find("docs/logo.png").automatic && !find("docs/logo.png").auto_excluded);
        assert!(!find("docs/custom.txt").automatic && !find("docs/custom.txt").auto_excluded);
    }

    #[test]
    fn standalone_requires_a_destination_and_can_be_discarded() {
        let (root, catalog, staging, _) = setup();
        let source = root.path().join("sample.dll");
        fs::write(&source, b"binary").unwrap();
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Standalone)
            .unwrap();
        assert_eq!(inspection.files[0].destination, None);
        assert_eq!(
            inspection.files[0].suggested_destination.as_deref(),
            Some("mods/sample.dll")
        );
        assert!(matches!(
            catalog.stage_import(request(&inspection, "sample", "Sample", "1")),
            Err(CoreError::InvalidImport(_))
        ));
        let mut request = request(&inspection, "sample", "Sample", "1");
        request.destinations[0].destination = Some("mods/sample.dll".into());
        catalog.stage_import(request).unwrap();
        assert!(staging.join("sample/1/payload/sample.dll").exists());
        assert!(
            catalog
                .list_mods()
                .unwrap()
                .iter()
                .any(|item| item.id == "sample")
        );
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Standalone)
            .unwrap();
        catalog.discard_import(&inspection.token).unwrap();
        assert!(
            !staging
                .join(".modmanager/imports")
                .join(&inspection.token)
                .exists()
        );
    }

    #[test]
    fn native_suggestions_distinguish_dll_mods_from_asi_plugins() {
        let (root, catalog, _, game) = setup();
        fs::create_dir(game.join("plugins")).unwrap();
        let dll = root.path().join("sample.dll");
        fs::write(&dll, b"dll").unwrap();
        let inspection = catalog
            .inspect_import(dll.to_str().unwrap().into(), SourceKind::Standalone)
            .unwrap();
        assert_eq!(inspection.files[0].destination, None);
        assert_eq!(
            inspection.files[0].suggested_destination.as_deref(),
            Some("mods/sample.dll")
        );
        fs::create_dir(game.join("mods")).unwrap();
        let inspection = catalog
            .inspect_import(dll.to_str().unwrap().into(), SourceKind::Standalone)
            .unwrap();
        assert_eq!(
            inspection.files[0].destination.as_deref(),
            Some("mods/sample.dll")
        );
        let archive_path = root.path().join("native.zip");
        archive(
            &archive_path,
            &[
                ("wrapper/sample.dll", b"dll"),
                ("wrapper/sample.asi", b"asi"),
            ],
        );
        let inspection = catalog
            .inspect_import(archive_path.to_str().unwrap().into(), SourceKind::Archive)
            .unwrap();
        assert_eq!(
            inspection
                .files
                .iter()
                .find(|file| file.path.ends_with(".dll"))
                .unwrap()
                .suggested_destination
                .as_deref(),
            Some("mods/sample.dll")
        );
        assert_eq!(
            inspection
                .files
                .iter()
                .find(|file| file.path.ends_with(".asi"))
                .unwrap()
                .destination
                .as_deref(),
            Some("plugins/sample.asi")
        );
    }

    #[test]
    fn manual_source_links_are_saved_without_linking_a_git_repository() {
        let (_root, catalog, _, _) = setup();
        let connection = catalog.connect().unwrap();
        connection
            .execute(
                "INSERT INTO mods (id,name,source_type) VALUES ('sample','Sample','archive')",
                [],
            )
            .unwrap();
        connection.execute("INSERT INTO mod_versions (mod_id,version,payload_path) VALUES ('sample','1','sample/1/payload')", []).unwrap();
        drop(connection);
        assert_eq!(
            catalog
                .set_mod_source_url("sample".into(), Some("https://example.com/mod".into()))
                .unwrap()
                .as_deref(),
            Some("https://example.com/mod")
        );
        let item = catalog.list_mods().unwrap().remove(0);
        assert_eq!(item.source_url.as_deref(), Some("https://example.com/mod"));
        assert!(item.repository.is_none());
        assert!(
            catalog
                .set_mod_source_url("sample".into(), Some("javascript:alert(1)".into()))
                .is_err()
        );
        assert!(
            catalog
                .set_repository("sample".into(), Some("owner/repo".into()))
                .is_err()
        );
        catalog.set_mod_source_url("sample".into(), None).unwrap();
        catalog
            .set_repository("sample".into(), Some("owner/repo".into()))
            .unwrap();
        assert!(
            catalog
                .set_mod_source_url("sample".into(), Some("https://example.com/mod".into()))
                .is_err()
        );
    }

    #[test]
    fn manual_source_url_can_be_saved_with_a_new_archive_import() {
        let (root, catalog, _, _) = setup();
        let source = root.path().join("sample.zip");
        archive(&source, &[("plugins/sample.asi", b"binary")]);
        let inspection = catalog
            .inspect_import(source.to_string_lossy().into(), SourceKind::Archive)
            .unwrap();
        let mut request = request(&inspection, "sample", "Sample", "1");
        request.source_url = Some("https://example.com/mod".into());
        let staged = catalog.stage_import(request).unwrap();
        assert_eq!(
            staged.source_url.as_deref(),
            Some("https://example.com/mod")
        );
        assert_eq!(
            catalog.list_mods().unwrap()[0].source_url.as_deref(),
            Some("https://example.com/mod")
        );
    }

    #[test]
    fn manual_git_urls_are_linked_on_import_and_edit() {
        let (root, catalog, _, _) = setup();
        let source = root.path().join("sample.zip");
        archive(&source, &[("plugins/sample.asi", b"binary")]);
        let inspection = catalog
            .inspect_import(source.to_string_lossy().into(), SourceKind::Archive)
            .unwrap();
        let mut request = request(&inspection, "sample", "Sample", "1");
        request.source_url = Some("https://github.com/owner/sample/releases/latest?ref=mod".into());
        let staged = catalog.stage_import(request).unwrap();
        assert_eq!(staged.repository.as_deref(), Some("owner/sample"));
        assert!(staged.source_url.is_none());
        catalog
            .set_mod_source_url(
                "sample".into(),
                Some("https://gitlab.com/group/sub/sample/-/releases".into()),
            )
            .unwrap();
        assert_eq!(
            catalog.list_mods().unwrap()[0].repository.as_deref(),
            Some("https://gitlab.com/group/sub/sample")
        );
    }

    #[test]
    fn reuses_explicit_destinations_and_exclusions_for_updated_archives() {
        let (_root, catalog, _, _) = setup();
        let connection = catalog.connect().unwrap();
        connection
            .execute(
                "INSERT INTO mods (id,name,source_type) VALUES ('sample','Sample','archive')",
                [],
            )
            .unwrap();
        connection.execute("INSERT INTO mod_versions (id,mod_id,version,payload_path) VALUES (1,'sample','1','sample/1/payload')", []).unwrap();
        connection.execute("INSERT INTO version_files (version_id,relative_path,destination,sha256,size_bytes,explicit_destination,explicit_exclusion) VALUES (1,'old/plugins/a.asi','custom/a.asi',?1,1,1,0), (1,'old/plugins/b.asi',NULL,?1,1,0,1)", [format!("{:0<64}", "a")]).unwrap();
        drop(connection);
        let decisions = catalog
            .import_decisions(
                "sample".into(),
                vec!["new/plugins/a.asi".into(), "new/plugins/b.asi".into()],
            )
            .unwrap();
        assert_eq!(
            decisions["new/plugins/a.asi"].destination.as_deref(),
            Some("custom/a.asi")
        );
        assert!(decisions["new/plugins/b.asi"].exclude);
    }

    #[test]
    fn refuses_an_unowned_staging_destination() {
        let (root, catalog, staging, _) = setup();
        let source = root.path().join("sample.dll");
        fs::write(&source, b"binary").unwrap();
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Standalone)
            .unwrap();
        fs::create_dir(staging.join("sample")).unwrap();
        fs::write(staging.join("sample/keep"), b"keep").unwrap();
        let mut request = request(&inspection, "sample", "Sample", "1");
        request.destinations[0].destination = Some("plugins/sample.dll".into());
        assert!(
            catalog
                .stage_import(request)
                .unwrap_err()
                .to_string()
                .contains("not owned")
        );
        assert_eq!(fs::read(staging.join("sample/keep")).unwrap(), b"keep");
    }

    #[test]
    fn rejects_traversal_and_duplicate_case_insensitive_archive_paths() {
        let (root, catalog, staging, _) = setup();
        let source = root.path().join("bad.zip");
        archive(&source, &[("../escape.asi", b"bad")]);
        assert!(matches!(
            catalog.inspect_import(source.to_str().unwrap().into(), SourceKind::Archive),
            Err(CoreError::InvalidImport(_))
        ));
        archive(&source, &[("plugins/A.asi", b"a"), ("plugins/a.asi", b"b")]);
        assert!(matches!(
            catalog.inspect_import(source.to_str().unwrap().into(), SourceKind::Archive),
            Err(CoreError::InvalidImport(_))
        ));
        assert_eq!(
            fs::read_dir(staging.join(".modmanager/imports"))
                .unwrap()
                .count(),
            0
        );
    }

    #[test]
    fn handles_vise_package_layout_and_unknown_roots_explicitly() {
        let (root, catalog, _, _) = setup();
        let source = root.path().join("package");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("vise.mod.json"), br#"{"schema":"vise.mod.v1","id":"sample","name":"Sample","version":"1","entry":"scripts/main.luau"}"#).unwrap();
        fs::create_dir(source.join("scripts")).unwrap();
        fs::write(source.join("scripts/main.luau"), b"script").unwrap();
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Folder)
            .unwrap();
        assert!(inspection.files.iter().all(|file| {
            file.destination
                .as_deref()
                .is_some_and(|destination| destination.starts_with("packages/sample/"))
        }));
        assert!(
            inspection
                .dependencies
                .iter()
                .any(|dependency| dependency.id == "vise")
        );
        assert!(
            inspection
                .metadata
                .as_ref()
                .unwrap()
                .dependencies
                .as_ref()
                .unwrap()
                .iter()
                .any(|dependency| dependency.id == "vise")
        );
        let unknown = root.path().join("unknown");
        fs::create_dir(&unknown).unwrap();
        fs::write(unknown.join("file.txt"), b"text").unwrap();
        let inspection = catalog
            .inspect_import(unknown.to_str().unwrap().into(), SourceKind::Folder)
            .unwrap();
        assert!(
            inspection
                .files
                .iter()
                .all(|file| file.destination.is_none())
        );
    }

    #[test]
    fn mods_json_selects_matching_entries_and_allows_native_packages() {
        let (root, catalog, _, _) = setup();
        let source = root.path().join("scripts-mod");
        fs::create_dir_all(source.join("scripts")).unwrap();
        fs::write(source.join("scripts/main.luau"), b"script").unwrap();
        fs::write(source.join("mods.json"), br#"{"mods":[{"id":"other","version":"1"},{"id":"sample","name":"Sample","version":"2","file":"scripts/main.luau"}]}"#).unwrap();
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Folder)
            .unwrap();
        assert_eq!(inspection.id.as_deref(), Some("sample"));
        assert_eq!(inspection.version.as_deref(), Some("2"));
        fs::write(source.join("plugins.asi"), b"native").unwrap();
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Folder)
            .unwrap();
        assert_eq!(inspection.id.as_deref(), Some("sample"));
        assert!(
            inspection
                .files
                .iter()
                .any(|file| file.path == "plugins.asi" && file.destination.is_some())
        );
    }

    #[test]
    fn script_metadata_prefers_general_manifest_and_warns_about_invalid_entries() {
        let (root, catalog, _, _) = setup();
        let source = root.path().join("scripts-mod");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("mods.json"), br#"{"mods":[]}"#).unwrap();
        assert!(
            catalog
                .inspect_import(source.to_str().unwrap().into(), SourceKind::Folder)
                .unwrap()
                .metadata_warnings
                .iter()
                .any(|warning| warning.contains("empty"))
        );
        fs::write(
            source.join("vmod.json"),
            br#"{"id":"preferred","version":"3"}"#,
        )
        .unwrap();
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Folder)
            .unwrap();
        assert_eq!(inspection.id.as_deref(), Some("preferred"));
        fs::remove_file(source.join("vmod.json")).unwrap();
        fs::write(
            source.join("mods.json"),
            br#"{"mods":[{"id":"broken","file":"../escape.luau"}]}"#,
        )
        .unwrap();
        assert!(
            catalog
                .inspect_import(source.to_str().unwrap().into(), SourceKind::Folder)
                .unwrap()
                .metadata_warnings
                .iter()
                .any(|warning| warning.contains("unsafe"))
        );
    }

    #[test]
    fn vise_schema_in_mods_json_is_detected_even_with_native_files() {
        let (root, catalog, _, _) = setup();
        let source = root.path().join("EpilogueVI-0.5.5");
        fs::create_dir_all(source.join("scripts")).unwrap();
        fs::write(source.join("scripts/main.luau"), b"script").unwrap();
        fs::write(source.join("plugins.asi"), b"native").unwrap();
        fs::write(source.join("mods.json"),br#"{"schema":"vise.mod_package.v1","id":"epilogue-vi","name":"Epilogue VI","version":"0.5.5","type":"luau","files":["scripts/main.luau"]}"#).unwrap();
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Folder)
            .unwrap();
        assert_eq!(inspection.id.as_deref(), Some("epilogue-vi"));
        assert_eq!(inspection.version.as_deref(), Some("0.5.5"));
        assert!(inspection.files.iter().all(|file| {
            file.destination
                .as_deref()
                .is_some_and(|path| path.starts_with("packages/epilogue-vi/"))
        }));
        assert!(inspection.metadata_warnings.is_empty());
    }

    #[test]
    fn compat_offers_epilogue_optional_library_and_excludes_release_media() {
        let (root, catalog, _, _) = setup();
        let source = root.path().join("epilogue-vi.zip");
        archive(
            &source,
            &[
                (
                    "mods.json",
                    br#"{"id":"epilogue-vi","name":"Epilogue VI","version":"0.5.5"}"#,
                ),
                ("scripts/epilogue_vi.luau", b"script"),
                ("optional/epilogue_vi_home.asi", b"native"),
                ("optional/epilogue_vi_home.so", b"linux"),
                ("images/cover.png", b"image"),
            ],
        );
        let inspection = catalog
            .inspect_import(source.to_string_lossy().into(), SourceKind::Archive)
            .unwrap();
        assert_eq!(inspection.compat_options[0].id, "extended-home");
        assert!(
            inspection
                .dependencies
                .iter()
                .any(|item| item.id == "vise" && item.range.as_deref() == Some(">=1.2.0"))
        );
        assert!(
            inspection
                .files
                .iter()
                .find(|file| file.path == "images/cover.png")
                .unwrap()
                .auto_excluded
        );
        let optional = inspection
            .files
            .iter()
            .find(|file| file.path == "optional/epilogue_vi_home.asi")
            .unwrap();
        assert!(optional.optional);
        assert_eq!(
            optional.suggested_destination.as_deref(),
            Some("plugins/epilogue_vi_home.asi")
        );
    }

    #[test]
    fn detects_changed_inspected_files_and_duplicate_destinations() {
        let (root, catalog, staging, _) = setup();
        let source = root.path().join("source");
        fs::create_dir(&source).unwrap();
        fs::create_dir(source.join("plugins")).unwrap();
        fs::write(source.join("plugins/a.asi"), b"a").unwrap();
        fs::write(source.join("plugins/b.asi"), b"b").unwrap();
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Folder)
            .unwrap();
        let mut duplicate = request(&inspection, "sample", "Sample", "1");
        duplicate.destinations[1].destination = duplicate.destinations[0].destination.clone();
        assert!(matches!(
            catalog.stage_import(duplicate),
            Err(CoreError::InvalidImport(_))
        ));
        fs::write(
            staging
                .join(".modmanager/imports")
                .join(&inspection.token)
                .join("payload/plugins/a.asi"),
            b"changed",
        )
        .unwrap();
        assert!(matches!(
            catalog.stage_import(request(&inspection, "sample", "Sample", "1")),
            Err(CoreError::InvalidImport(_))
        ));
        assert!(catalog.list_mods().unwrap().is_empty());
    }

    #[test]
    fn rejects_archive_symbolic_links() {
        let (root, catalog, _, _) = setup();
        let source = root.path().join("link.zip");
        let mut zip = zip::ZipWriter::new(File::create(&source).unwrap());
        zip.add_symlink("plugins/link.asi", "outside", SimpleFileOptions::default())
            .unwrap();
        zip.finish().unwrap();
        assert!(
            matches!(catalog.inspect_import(source.to_str().unwrap().into(), SourceKind::Archive), Err(CoreError::InvalidImport(message)) if message.contains("links"))
        );
    }

    #[test]
    fn honors_exact_archive_limits() {
        let mut entries = Limits {
            entries: MAX_ENTRIES - 1,
            bytes: 0,
        };
        entries.add(0).unwrap();
        assert!(entries.add(0).is_err());
        let mut bytes = Limits {
            entries: 0,
            bytes: MAX_BYTES - 1,
        };
        bytes.add(1).unwrap();
        assert!(bytes.add(1).is_err());
    }

    #[test]
    fn loader_bundle_keeps_runtime_and_marks_nonessential_files_optional() {
        let (root, catalog, staging, _) = setup();
        let source = root.path().join("VISE-Runner-Bundle-1.0.1-windows-x64.zip");
        archive(
            &source,
            &[
                (
                    "VISE-Runner-Bundle-1.0.1-windows-x64/xinput1_4.dll",
                    b"core",
                ),
                ("VISE-Runner-Bundle-1.0.1-windows-x64/vise.ini", b"ini"),
                (
                    "VISE-Runner-Bundle-1.0.1-windows-x64/profiles/1.0.2.1.json",
                    b"profile",
                ),
                (
                    "VISE-Runner-Bundle-1.0.1-windows-x64/plugins/vise-menu.asi",
                    b"menu",
                ),
                (
                    "VISE-Runner-Bundle-1.0.1-windows-x64/scripts/lib/runtime.luau",
                    b"lib",
                ),
                (
                    "VISE-Runner-Bundle-1.0.1-windows-x64/scripts/examples/demo.luau",
                    b"demo",
                ),
                (
                    "VISE-Runner-Bundle-1.0.1-windows-x64/docs/readme.md",
                    b"docs",
                ),
                (
                    "VISE-Runner-Bundle-1.0.1-windows-x64/optional/extra.zip",
                    b"optional",
                ),
            ],
        );
        let inspection = catalog
            .inspect_loader(source.to_str().unwrap().into())
            .unwrap();
        assert_eq!(inspection.id.as_deref(), Some("vise"));
        assert_eq!(inspection.version.as_deref(), Some("1.0.1"));
        assert!(
            inspection
                .files
                .iter()
                .filter(|file| file.path.ends_with("xinput1_4.dll")
                    || file.path.ends_with("vise.ini")
                    || file.path.contains("profiles/")
                    || file.path.contains("plugins/")
                    || file.path.contains("scripts/lib/"))
                .all(|file| file.destination.is_some())
        );
        assert!(
            inspection
                .files
                .iter()
                .filter(|file| file.path.contains("docs/")
                    || file.path.contains("examples/")
                    || file.path.contains("optional/"))
                .all(|file| file.optional && file.destination.is_none())
        );
        assert!(
            inspection
                .files
                .iter()
                .filter(|file| file.path.contains("docs/")
                    || file.path.contains("examples/")
                    || file.path.contains("optional/"))
                .all(|file| file.auto_excluded)
        );
        let request = request(&inspection, "vise", "VISE", "1.0.1");
        catalog.stage_import(request).unwrap();
        assert!(staging.join("vise/1.0.1/payload/scripts/lib").is_dir());
        assert!(
            catalog
                .list_mods()
                .unwrap()
                .iter()
                .any(|mod_item| mod_item.id == "vise")
        );
    }

    #[test]
    fn vise_creates_scripts_lib_even_when_the_archive_has_no_library_files() {
        let (root, catalog, staging, game) = setup();
        let source = root.path().join("VISE-Runner-Bundle-1.0.1-windows-x64.zip");
        archive(
            &source,
            &[(
                "VISE-Runner-Bundle-1.0.1-windows-x64/xinput1_4.dll",
                b"core",
            )],
        );
        let inspection = catalog
            .inspect_loader(source.to_str().unwrap().into())
            .unwrap();
        catalog
            .stage_import(request(&inspection, "vise", "VISE", "1.0.1"))
            .unwrap();
        assert!(staging.join("vise/1.0.1/payload/scripts/lib").is_dir());
        assert!(
            catalog
                .plan_deployment("vise".into(), "1.0.1".into())
                .unwrap()
                .directories
                .iter()
                .any(|directory| directory == "scripts/lib")
        );
        catalog
            .apply_deployment(crate::core::deployment::ApplyRequest {
                mod_id: "vise".into(),
                version: "1.0.1".into(),
                resolutions: vec![],
            })
            .unwrap();
        assert!(game.join("scripts/lib").is_dir());
    }

    #[test]
    fn infers_identity_from_filenames_and_allows_explicit_file_exclusion() {
        let inferred = infer_identity("CustomRadio-2.0.4.zip", false);
        assert_eq!(
            infer_identity("AirPods-Max-VI-v4.0.0-VISE.zip", false)
                .version
                .as_deref(),
            Some("4.0.0")
        );
        assert_eq!(
            infer_identity("Example-v4.0.0-rc2-VISE.zip", false)
                .version
                .as_deref(),
            Some("4.0.0-rc2")
        );
        assert_eq!(
            infer_identity("Example-v4.0.0-rc2.zip", false)
                .version
                .as_deref(),
            Some("4.0.0-rc2")
        );
        assert_eq!(inferred.id.as_deref(), Some("custom-radio"));
        assert_eq!(inferred.name.as_deref(), Some("Custom Radio"));
        assert_eq!(inferred.version.as_deref(), Some("2.0.4"));
        let (root, catalog, _, _) = setup();
        let source = root.path().join("sample-mod-1.2.0");
        fs::create_dir_all(source.join("plugins")).unwrap();
        fs::write(source.join("plugins/a.asi"), b"a").unwrap();
        fs::write(source.join("plugins/b.asi"), b"b").unwrap();
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Folder)
            .unwrap();
        assert_eq!(inspection.id.as_deref(), Some("sample-mod"));
        assert_eq!(inspection.version.as_deref(), Some("1.2.0"));
        let mut request = request(&inspection, "sample", "Sample", "1");
        request.destinations[0].destination = None;
        request.destinations[0].exclude = true;
        catalog.stage_import(request).unwrap();
        assert_eq!(catalog.list_mods().unwrap().len(), 1);
    }

    #[test]
    fn infers_hyphenated_archive_versions_without_losing_plus_names() {
        for (filename, id, name, version) in [
            (
                "Adrenaline-Plus-0-1-2.zip",
                "adrenaline-plus",
                "Adrenaline Plus",
                "0.1.2",
            ),
            ("Trunk-Plus-0-1-1.zip", "trunk-plus", "Trunk Plus", "0.1.1"),
            (
                "Zombix-Plus-0-1-2.zip",
                "zombix-plus",
                "Zombix Plus",
                "0.1.2",
            ),
            ("Example-v1_2_3-VISE.zip", "example", "Example", "1.2.3"),
            ("Example-1-2-3-rc2.zip", "example", "Example", "1.2.3-rc2"),
            (
                "Example-1-2-3-windows-x64.zip",
                "example",
                "Example",
                "1.2.3",
            ),
        ] {
            let identity = infer_identity(filename, false);
            assert_eq!(identity.id.as_deref(), Some(id), "{filename}");
            assert_eq!(identity.name.as_deref(), Some(name), "{filename}");
            assert_eq!(identity.version.as_deref(), Some(version), "{filename}");
        }
        let (root, catalog, _, _) = setup();
        for (filename, id, name, version) in [
            (
                "Adrenaline-Plus-0-1-2.zip",
                "adrenaline-plus",
                "Adrenaline Plus",
                "0.1.2",
            ),
            ("Trunk-Plus-0-1-1.zip", "trunk-plus", "Trunk Plus", "0.1.1"),
            (
                "Zombix-Plus-0-1-2.zip",
                "zombix-plus",
                "Zombix Plus",
                "0.1.2",
            ),
        ] {
            let source = root.path().join(filename);
            archive(&source, &[("plugins/sample.asi", b"mod")]);
            let inspection = catalog
                .inspect_import(source.to_string_lossy().into(), SourceKind::Archive)
                .unwrap();
            assert_eq!(inspection.id.as_deref(), Some(id));
            assert_eq!(inspection.name.as_deref(), Some(name));
            assert_eq!(inspection.version.as_deref(), Some(version));
        }
    }

    #[test]
    fn manual_case_variant_reuses_mod_and_dependency_tracking() {
        let (root, catalog, _, _) = setup();
        for (filename, version) in [("first.zip", "1"), ("second.zip", "2")] {
            let source = root.path().join(filename);
            archive(&source, &[("plugins/sample.asi", b"mod")]);
            let inspection = catalog
                .inspect_import(source.to_string_lossy().into(), SourceKind::Archive)
                .unwrap();
            let mut request = request(
                &inspection,
                if version == "1" { "sample" } else { "SAMPLE" },
                "Sample",
                version,
            );
            if version == "2" {
                request.dependencies = vec![crate::core::dependencies::Dependency {
                    id: "BASE".into(),
                    range: None,
                    optional: false,
                }];
            }
            let staged = catalog.stage_import(request).unwrap();
            assert_eq!(staged.id, "sample");
        }
        assert_eq!(catalog.list_mods().unwrap().len(), 1);
        assert_eq!(
            catalog.dependencies("sample".into(), "2".into()).unwrap()[0].id,
            "BASE"
        );
        assert!(catalog.dependency_issues().unwrap().contains_key("sample"));
        let base = root.path().join("base.zip");
        archive(&base, &[("plugins/base.asi", b"base")]);
        let inspection = catalog
            .inspect_import(base.to_string_lossy().into(), SourceKind::Archive)
            .unwrap();
        catalog
            .stage_import(request(&inspection, "base", "Base", "1"))
            .unwrap();
        assert_eq!(
            catalog.dependency_issues().unwrap()["sample"][0].status,
            "unavailable"
        );
    }

    #[test]
    fn generic_local_folder_names_require_identity_review() {
        let (root, catalog, _, _) = setup();
        for name in ["release", "dist", "mod", "build", "output"] {
            let folder = root.path().join(name);
            fs::create_dir_all(folder.join("plugins")).unwrap();
            fs::write(folder.join("plugins/a.asi"), b"mod").unwrap();
            let inspection = catalog
                .inspect_import(folder.to_string_lossy().into(), SourceKind::Folder)
                .unwrap();
            assert!(inspection.id.is_none(), "{name}");
            assert!(inspection.name.is_none(), "{name}");
        }
    }

    #[test]
    fn automatic_exclusions_can_be_explicitly_overridden() {
        let (root, catalog, _, _) = setup();
        let source = root.path().join("sample");
        fs::create_dir_all(source.join("plugins")).unwrap();
        fs::write(source.join("plugins/a.asi"), b"a").unwrap();
        fs::write(source.join("README.md"), b"docs").unwrap();
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Folder)
            .unwrap();
        assert!(
            inspection
                .files
                .iter()
                .find(|file| file.path == "README.md")
                .unwrap()
                .auto_excluded
        );
        let mut request = request(&inspection, "sample", "Sample", "1");
        request
            .destinations
            .iter_mut()
            .find(|file| file.path == "README.md")
            .unwrap()
            .destination = Some("plugins/README.md".into());
        catalog.stage_import(request).unwrap();
        let connection = catalog.connect().unwrap();
        let explicit: bool = connection
            .query_row(
                "SELECT explicit_destination FROM version_files WHERE relative_path='README.md'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(explicit);
    }

    #[test]
    fn global_exclusions_are_marked_and_can_be_overridden_per_file() {
        let (root, catalog, _, _) = setup();
        catalog
            .set_exclusions(None, vec!["plugins/*.asi".into()])
            .unwrap();
        let source = root.path().join("sample");
        fs::create_dir_all(source.join("plugins")).unwrap();
        fs::write(source.join("plugins/a.asi"), b"a").unwrap();
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Folder)
            .unwrap();
        let file = inspection
            .files
            .iter()
            .find(|file| file.path == "plugins/a.asi")
            .unwrap();
        assert!(file.auto_excluded);
        assert_eq!(file.suggested_destination.as_deref(), Some("plugins/a.asi"));
        let mut request = request(&inspection, "sample", "Sample", "1");
        request.destinations[0].destination = Some("plugins/a.asi".into());
        catalog.stage_import(request).unwrap();
        let connection = catalog.connect().unwrap();
        let overridden: bool = connection
            .query_row(
                "SELECT exclusion_override FROM version_files WHERE relative_path='plugins/a.asi'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(overridden);
    }

    #[test]
    fn pairs_ini_with_native_and_suggests_loader_dependency() {
        let (root, catalog, _, _) = setup();
        let source = root.path().join("sample");
        fs::create_dir_all(source.join("plugins")).unwrap();
        fs::write(source.join("plugins/foo.asi"), b"native").unwrap();
        fs::write(source.join("foo.ini"), b"config").unwrap();
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Folder)
            .unwrap();
        assert_eq!(
            inspection
                .files
                .iter()
                .find(|file| file.path == "foo.ini")
                .unwrap()
                .destination
                .as_deref(),
            Some("plugins/foo.ini")
        );
        assert!(
            inspection
                .dependencies
                .iter()
                .any(|dependency| dependency.id == "vise")
        );
    }

    #[test]
    fn loader_excludes_disabled_and_development_artifacts() {
        assert_eq!(loader_destination("plugins/.disabled/foo.asi"), None);
        assert_eq!(loader_destination("plugins/foo.pdb"), None);
        assert_eq!(
            loader_destination("scripts/lib/runtime.luau"),
            Some("scripts/lib/runtime.luau".into())
        );
        assert_eq!(
            loader_destination("scripts/lib/src/runtime.luau"),
            Some("scripts/lib/src/runtime.luau".into())
        );
        assert_eq!(
            loader_destination("bin/profiles/1.0.2.1.json"),
            Some("profiles/1.0.2.1.json".into())
        );
    }

    #[test]
    fn cleans_staged_downloads_and_only_expired_managed_temporary_folders() {
        let root = tempfile::tempdir().unwrap();
        let staging = root.path().join("staging");
        fs::create_dir(&staging).unwrap();
        let catalog = Catalog::new(catalog_path(&root.path().join("data")));
        catalog
            .save_settings(Settings {
                staging_path: Some(staging.to_str().unwrap().into()),
                game_path: None,
            })
            .unwrap();
        let staging = PathBuf::from(catalog.settings().unwrap().staging_path.unwrap());
        let downloads = staging.join(".modmanager/downloads");
        let folder = downloads.join(Uuid::new_v4().to_string());
        fs::create_dir_all(&folder).unwrap();
        let archive = folder.join("sample-1.0.0.zip");
        let mut zip = zip::ZipWriter::new(File::create(&archive).unwrap());
        zip.start_file("plugins/a.asi", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"mod").unwrap();
        zip.finish().unwrap();
        let inspection = catalog
            .inspect_import(archive.to_str().unwrap().into(), SourceKind::Archive)
            .unwrap();
        catalog
            .stage_import(StageRequest {
                token: inspection.token,
                id: "sample".into(),
                name: "Sample".into(),
                version: "1.0.0".into(),
                dependencies: vec![],
                exclusions: None,
                source_url: None,
                destinations: inspection
                    .files
                    .iter()
                    .map(|file| Destination {
                        path: file.path.clone(),
                        destination: file.destination.clone(),
                        exclude: false,
                        config_override: None,
                    })
                    .collect(),
            })
            .unwrap();
        assert!(!folder.exists());
        assert!(
            staging
                .join("sample/1.0.0/source/sample-1.0.0.zip")
                .is_file()
        );

        let abandoned = downloads.join(Uuid::new_v4().to_string());
        let unknown = downloads.join("keep-me");
        fs::create_dir_all(&abandoned).unwrap();
        fs::create_dir_all(&unknown).unwrap();
        assert_eq!(
            catalog.clean_temporary(Duration::from_secs(3600)).unwrap(),
            0
        );
        assert!(abandoned.exists());
        assert_eq!(catalog.clean_temporary(Duration::ZERO).unwrap(), 1);
        assert!(!abandoned.exists() && unknown.exists());
    }
}
