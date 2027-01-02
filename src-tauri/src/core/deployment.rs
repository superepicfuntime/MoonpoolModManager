use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::catalog::Catalog;
use super::dependencies::{self, DependencyWarning};
use super::error::CoreError;
use super::files::set_readonly;
use super::import::hash;
use super::paths;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanStatus {
    Ready,
    Unowned,
    Edited,
    OtherMod,
    Resolved,
    Unsafe,
    Excluded,
    Preserved,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeploymentResult {
    pub hard_links: usize,
    pub copies: usize,
    pub symlinks: usize,
    pub removed: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    HardLink,
    HardLinkOnly,
    Copy,
    Symlink,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    BackupReplace,
    Skip,
    Keep,
    RemoveExcluded,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanFile {
    pub destination: String,
    pub status: PlanStatus,
    pub owner: Option<String>,
    pub mode: Mode,
    pub existing_hash: Option<String>,
    pub detail: String,
    #[serde(default)]
    pub remove: bool,
    #[serde(default)]
    pub excluded: bool,
    #[serde(default)]
    pub changed: bool,
    #[serde(default)]
    pub automatic: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeploymentPlan {
    pub mod_id: String,
    pub version: String,
    pub files: Vec<PlanFile>,
    pub warnings: Vec<DependencyWarning>,
    #[serde(default)]
    pub directories: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictChoice {
    pub destination: String,
    pub action: Resolution,
    pub observed_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyRequest {
    pub mod_id: String,
    pub version: String,
    pub resolutions: Vec<ConflictChoice>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FileRecord {
    id: i64,
    relative: String,
    destination: String,
    sha256: String,
    explicit: bool,
    exclusion_override: bool,
    config_override: Option<bool>,
}

struct StaleFile {
    destination: String,
    staged: String,
    staged_hash: String,
    backup: Option<(String, String)>,
    config_override: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Owner {
    mod_id: String,
    version: String,
    hash: String,
    backup: Option<(String, String)>,
    mode: String,
    staged: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RecoveryEntry {
    destination: String,
    staged: String,
    staged_hash: String,
    previous_hash: Option<String>,
    backup: Option<(String, String)>,
    rollback_backup: Option<(String, String)>,
    mode: Option<Mode>,
    restore: bool,
    changed: bool,
    #[serde(default)]
    remove: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Journal {
    action: String,
    game: String,
    staging: String,
    entries: Vec<RecoveryEntry>,
}

impl Catalog {
    pub fn verify_deployments(&self) -> Result<HashMap<String, Vec<String>>, CoreError> {
        let connection = self.connect()?;
        let mut query = connection.prepare("SELECT m.id,v.version FROM mods m JOIN mod_versions v ON v.mod_id=m.id JOIN deployments d ON d.version_id=v.id WHERE d.profile_id=(SELECT id FROM active_profile) AND d.status='enabled' ORDER BY m.id")?;
        let mods = query
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(query);
        let mut results = HashMap::new();
        for (mod_id, version) in mods {
            let issues = match verify_deployment(&connection, &mod_id, &version) {
                Ok(issues) => issues,
                Err(error) => vec![error.to_string()],
            };
            results.insert(mod_id, issues);
        }
        Ok(results)
    }

    pub fn plan_deployment(
        &self,
        mod_id: String,
        version: String,
    ) -> Result<DeploymentPlan, CoreError> {
        paths::id(&mod_id)?;
        paths::version(&version)?;
        let connection = self.connect()?;
        let (game, staging) = roots(&connection)?;
        let strategy = connection
            .query_row(
                "SELECT value FROM settings WHERE key=?1",
                [format!("mod_strategy:{mod_id}")],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        let strategy = match strategy {
            Some(strategy) => strategy,
            None => connection
                .query_row(
                    "SELECT value FROM settings WHERE key='deployment_strategy'",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
                .unwrap_or_else(|| "auto".into()),
        };
        let same = same_volume(&staging, &game)?;
        let (version_id, payload) = version_record(&connection, &mod_id, &version)?;
        let records = files(&connection, version_id)?;
        let exclusions = super::exclusions::matcher(&connection, &mod_id)?;
        let prior_deployment: bool = connection.query_row("SELECT EXISTS(SELECT 1 FROM deployments d JOIN mod_versions v ON v.id=d.version_id WHERE d.profile_id=(SELECT id FROM active_profile) AND v.mod_id=?1 AND v.version<>?2 AND d.status='enabled')", params![mod_id, version], |row| row.get(0))?;
        let mut plan = Vec::new();
        let destinations = records
            .iter()
            .map(|record| paths::key(&PathBuf::from(&record.destination)))
            .collect::<std::collections::HashSet<_>>();
        for record in records {
            let config = paths::config_for(&record.destination, record.config_override);
            if config && config_exists(&game, &record.destination)? {
                plan.push(PlanFile {
                    destination: record.destination,
                    status: PlanStatus::Preserved,
                    owner: None,
                    mode: Mode::Copy,
                    existing_hash: None,
                    detail: if prior_deployment { "Existing configuration preserved; open Mod settings to check for new defaults.".into() } else { "Existing configuration preserved; it will not be overwritten.".into() },
                    remove: false,
                    excluded: true,
                    changed: false,
                    automatic: false,
                });
                continue;
            }
            let staged = staging
                .join(&payload)
                .join(paths::relative(&record.relative)?);
            if !staged.is_file() {
                return Err(deployment(format!(
                    "staged file missing for {mod_id} {version}: {}; re-import this version before deploying",
                    record.relative
                )));
            }
            // Earlier versions hard linked configurations, so mods saved settings
            // into the staged copy. Those are still the user's settings.
            let staged_hash = if config { None } else { Some(hash(&staged)?) };
            if staged_hash
                .as_deref()
                .is_some_and(|hash| hash != record.sha256)
            {
                return Err(deployment(format!(
                    "staged file changed: {}; re-import a known-good version before deploying",
                    record.relative
                )));
            }
            let current_owner = owner(&connection, &record.destination)?;
            let (status, owner_id, existing_hash, detail) = inspect_destination(
                &connection,
                &game,
                &record.destination,
                &mod_id,
                &version,
                staged_hash.as_deref().map(|hash| (staged.as_path(), hash)),
                current_owner.as_ref(),
            )?;
            let status = if status == PlanStatus::OtherMod
                && let Some(owner) = &owner_id
                && super::ownership::resolved(&connection, &record.destination, &mod_id, owner)?
            {
                PlanStatus::Resolved
            } else {
                status
            };
            let changed = if let Some(current_owner) = current_owner {
                current_owner.mod_id != mod_id
                    || current_owner.hash != record.sha256
                    || existing_hash.as_deref() != Some(record.sha256.as_str())
            } else {
                true
            };
            let automatic = if !record.explicit && !record.exclusion_override {
                super::exclusions::automatic(&record.relative)
                    .or_else(|| super::exclusions::automatic(&record.destination))
            } else {
                None
            };
            let excluded = (!record.exclusion_override && exclusions.is_match(&record.destination))
                || automatic.is_some();
            let remove = excluded && owner_id.as_deref() == Some(mod_id.as_str());
            let (status, detail) = if excluded {
                (
                    if status == PlanStatus::Edited {
                        PlanStatus::Edited
                    } else {
                        PlanStatus::Excluded
                    },
                    if remove {
                        "Excluded by a rule; explicitly approve removal of this managed file."
                            .into()
                    } else {
                        automatic
                            .map(|reason| format!("Automatically excluded: {reason}."))
                            .unwrap_or_else(|| {
                                "Excluded by a rule; this file will not be deployed.".into()
                            })
                    },
                )
            } else {
                (status, detail)
            };
            let (mode, status, detail) = match strategy.as_str() {
                _ if config => (Mode::Copy, status, detail),
                "copy" => (Mode::Copy, status, detail),
                "symlink" => (Mode::Symlink, status, detail),
                "hard_link" if !same && !excluded => (
                    Mode::HardLinkOnly,
                    PlanStatus::Unsafe,
                    "Hard links only selected, but staging and game are on different volumes."
                        .into(),
                ),
                "hard_link" => (Mode::HardLinkOnly, status, detail),
                _ if same => (Mode::HardLink, status, detail),
                _ => (Mode::Copy, status, detail),
            };
            plan.push(PlanFile {
                destination: record.destination,
                status,
                owner: owner_id,
                mode,
                existing_hash,
                detail,
                remove,
                excluded,
                changed: if excluded { remove } else { changed },
                automatic: automatic.is_some(),
            });
        }
        for stale in stale_owned(&connection, &mod_id)? {
            if paths::config_for(&stale.destination, stale.config_override)
                || destinations.contains(&paths::key(&PathBuf::from(&stale.destination)))
            {
                continue;
            }
            let current = match existing(&game, &stale.destination) {
                Ok(value) => value,
                Err(CoreError::Deployment(message)) => {
                    plan.push(PlanFile {
                        destination: stale.destination,
                        status: PlanStatus::Unsafe,
                        owner: Some(mod_id.clone()),
                        mode: Mode::Copy,
                        existing_hash: None,
                        detail: message,
                        remove: true,
                        excluded: false,
                        changed: true,
                        automatic: false,
                    });
                    continue;
                }
                Err(error) => return Err(error),
            };
            let status = if current
                .as_ref()
                .is_some_and(|hash| hash != &stale.staged_hash)
            {
                PlanStatus::Edited
            } else {
                PlanStatus::Ready
            };
            plan.push(PlanFile {
                destination: stale.destination,
                status,
                owner: Some(mod_id.clone()),
                mode: Mode::Copy,
                existing_hash: current,
                detail:
                    "This file is no longer mapped by the selected version and will be removed."
                        .into(),
                remove: true,
                excluded: false,
                changed: true,
                automatic: false,
            });
        }
        let loader = connection
            .query_row("SELECT loader FROM mods WHERE id=?1", [&mod_id], |row| {
                row.get::<_, bool>(0)
            })
            .optional()?
            .unwrap_or(false);
        let directories = if loader {
            vec!["scripts/lib".into()]
        } else {
            Vec::new()
        };
        Ok(DeploymentPlan {
            mod_id,
            version,
            files: plan,
            warnings: dependencies::warnings(&connection, version_id)?,
            directories,
        })
    }

    pub fn apply_deployment(&self, request: ApplyRequest) -> Result<DeploymentResult, CoreError> {
        self.apply_deployment_filtered(request, None)
    }

    fn apply_deployment_filtered(
        &self,
        request: ApplyRequest,
        only: Option<&[String]>,
    ) -> Result<DeploymentResult, CoreError> {
        let _mod_deployment = self.begin_mod_deployment(&request.mod_id)?;
        let _operation = self.begin_operation()?;
        let _deployment = self.begin_deployment()?;
        let _critical = self.begin_critical_operation()?;
        release_configs(&self.connect()?)?;
        let plan = self.plan_deployment(request.mod_id.clone(), request.version.clone())?;
        if plan.files.is_empty() {
            return Err(deployment("this version has no deployable files"));
        }
        let connection = self.connect()?;
        let (game, staging) = roots(&connection)?;
        let (version_id, payload) = version_record(&connection, &request.mod_id, &request.version)?;
        let records = files(&connection, version_id)?
            .into_iter()
            .filter(|record| {
                only.is_none_or(|only| {
                    only.iter().any(|destination| {
                        paths::key(&PathBuf::from(destination))
                            == paths::key(&PathBuf::from(&record.destination))
                    })
                })
            })
            .collect::<Vec<_>>();
        let choices: HashMap<_, _> = request
            .resolutions
            .iter()
            .map(|choice| (paths::key(&PathBuf::from(&choice.destination)), choice))
            .collect();
        if choices.len() != request.resolutions.len() {
            return Err(deployment("duplicate conflict resolutions"));
        }
        if choices.keys().any(|key| {
            !plan
                .files
                .iter()
                .any(|file| paths::key(&PathBuf::from(&file.destination)) == *key)
        }) {
            return Err(deployment(
                "a resolution refers to a destination that is not in this plan",
            ));
        }
        let mut selected = Vec::new();
        let mut skipped = Vec::new();
        for record in records {
            let item = plan
                .files
                .iter()
                .find(|item| item.destination == record.destination)
                .ok_or_else(|| deployment("deployment plan changed"))?;
            let choice = choices.get(&paths::key(&PathBuf::from(&record.destination)));
            if item.excluded && !item.remove {
                continue;
            }
            if item.remove {
                continue;
            }
            if let Some(choice) = choice
                && choice.observed_hash != item.existing_hash
            {
                return Err(deployment(format!(
                    "{} changed after review; refresh the plan",
                    record.destination
                )));
            }
            if matches!(item.status, PlanStatus::Unsafe) {
                return Err(deployment(format!(
                    "{}: {}",
                    record.destination, item.detail
                )));
            }
            if matches!(item.status, PlanStatus::OtherMod) {
                if choice.is_some_and(|choice| choice.action == Resolution::Skip) {
                    if let Some(owner) = &item.owner {
                        skipped.push((record.destination.clone(), record.id, owner.clone()));
                    }
                    continue;
                }
                if !choice.is_some_and(|choice| choice.action == Resolution::BackupReplace) {
                    return Err(deployment(format!(
                        "{} is owned by another mod; choose which mod should own this file",
                        record.destination
                    )));
                }
            }
            if item.status == PlanStatus::Resolved {
                if choice.is_none_or(|choice| choice.action == Resolution::Skip) {
                    continue;
                }
                if choice.is_some_and(|choice| choice.action != Resolution::BackupReplace) {
                    return Err(deployment(format!(
                        "{} is owned by another mod; choose which mod should own this file",
                        record.destination
                    )));
                }
            }
            if matches!(item.status, PlanStatus::Unowned | PlanStatus::Edited) {
                match choice.map(|choice| &choice.action) {
                    Some(Resolution::Skip | Resolution::Keep) => continue,
                    Some(Resolution::BackupReplace) => {}
                    _ => {
                        return Err(deployment(format!(
                            "resolve {} before applying",
                            record.destination
                        )));
                    }
                }
            } else if matches!(item.status, PlanStatus::OtherMod | PlanStatus::Resolved) {
            } else if choice.is_some_and(|choice| choice.action == Resolution::Skip) {
                continue;
            } else if choice.is_some() {
                return Err(deployment(format!(
                    "{} has no conflict to resolve",
                    record.destination
                )));
            }
            selected.push((
                record,
                item.clone(),
                choice.is_some_and(|choice| choice.action == Resolution::BackupReplace),
            ));
        }
        let mut entries = Vec::new();
        for (record, item, backup_choice) in &selected {
            let staged = format!("{}/{}", payload, record.relative);
            let staged_hash = if paths::config_for(&record.destination, record.config_override) {
                hash(&staging.join(paths::relative(&staged)?))?
            } else {
                record.sha256.clone()
            };
            let existing_owner = owner(&connection, &record.destination)?;
            let backup = if *backup_choice
                && !matches!(item.status, PlanStatus::OtherMod | PlanStatus::Resolved)
                && item.existing_hash.is_some()
            {
                let path = format!(
                    "backups/{}/{}",
                    Uuid::new_v4(),
                    Path::new(&record.destination)
                        .file_name()
                        .and_then(|name| name.to_str())
                        .ok_or_else(|| deployment("invalid backup filename"))?
                );
                Some((
                    path,
                    item.existing_hash
                        .clone()
                        .ok_or_else(|| deployment("missing backup hash"))?,
                ))
            } else {
                existing_owner
                    .as_ref()
                    .and_then(|owner| owner.backup.clone())
            };
            let strategy_change = existing_owner
                .as_ref()
                .is_some_and(|owner| (owner.mode == "symlink") != (item.mode == Mode::Symlink));
            let rollback_backup = if item.existing_hash.is_some()
                && (item.existing_hash != Some(record.sha256.clone()) || strategy_change)
            {
                if *backup_choice
                    && !matches!(item.status, PlanStatus::OtherMod | PlanStatus::Resolved)
                {
                    backup.clone()
                } else {
                    let path = format!(
                        "backups/{}/{}",
                        Uuid::new_v4(),
                        Path::new(&record.destination)
                            .file_name()
                            .and_then(|name| name.to_str())
                            .ok_or_else(|| deployment("invalid backup filename"))?
                    );
                    Some((
                        path,
                        item.existing_hash
                            .clone()
                            .ok_or_else(|| deployment("missing rollback hash"))?,
                    ))
                }
            } else {
                None
            };
            entries.push(RecoveryEntry {
                destination: record.destination.clone(),
                staged,
                staged_hash,
                previous_hash: item.existing_hash.clone(),
                backup,
                rollback_backup,
                mode: None,
                restore: false,
                changed: false,
                remove: false,
            });
        }
        let mut stale_files = stale_owned(&connection, &request.mod_id)?
            .into_iter()
            .map(|entry| (entry.destination.clone(), entry))
            .collect::<HashMap<_, _>>();
        for item in plan.files.iter().filter(|item| {
            item.remove
                && only.is_none_or(|only| {
                    only.iter().any(|destination| {
                        paths::key(&PathBuf::from(destination))
                            == paths::key(&PathBuf::from(&item.destination))
                    })
                })
        }) {
            let choice = choices.get(&paths::key(&PathBuf::from(&item.destination)));
            if choice.is_some_and(|choice| choice.observed_hash != item.existing_hash) {
                return Err(deployment(format!(
                    "{} changed after review; refresh the plan",
                    item.destination
                )));
            }
            if item.status == PlanStatus::Unsafe {
                return Err(deployment(format!("{}: {}", item.destination, item.detail)));
            }
            if item.status == PlanStatus::Edited
                && !choice.is_some_and(|choice| {
                    choice.action == Resolution::BackupReplace
                        || choice.action == Resolution::Skip
                        || choice.action == Resolution::Keep
                })
            {
                return Err(deployment(format!(
                    "resolve {} before applying",
                    item.destination
                )));
            }
            if item.status == PlanStatus::Excluded
                && !choice.is_some_and(|choice| {
                    choice.action == Resolution::RemoveExcluded
                        || choice.action == Resolution::Skip
                        || choice.action == Resolution::Keep
                })
            {
                return Err(deployment(format!(
                    "approve removal of excluded file {} or skip it",
                    item.destination
                )));
            }
            if item.status == PlanStatus::Ready
                && choice.is_some_and(|choice| choice.action != Resolution::Skip)
            {
                return Err(deployment(format!(
                    "{} has no conflict to resolve",
                    item.destination
                )));
            }
            if choice.is_some_and(|choice| {
                choice.action == Resolution::Skip || choice.action == Resolution::Keep
            }) {
                continue;
            }
            let stale = stale_files
                .remove(&item.destination)
                .ok_or_else(|| deployment("ownership changed during review"))?;
            let backup = if choice.is_some_and(|choice| choice.action == Resolution::BackupReplace)
                && item.existing_hash.is_some()
            {
                Some((
                    format!(
                        "backups/{}/{}",
                        Uuid::new_v4(),
                        Path::new(&item.destination)
                            .file_name()
                            .and_then(|name| name.to_str())
                            .ok_or_else(|| deployment("invalid backup filename"))?
                    ),
                    item.existing_hash
                        .clone()
                        .ok_or_else(|| deployment("missing backup hash"))?,
                ))
            } else {
                stale.backup
            };
            entries.push(RecoveryEntry {
                destination: stale.destination,
                staged: stale.staged,
                staged_hash: stale.staged_hash,
                previous_hash: item.existing_hash.clone(),
                backup,
                rollback_backup: None,
                mode: None,
                restore: true,
                changed: false,
                remove: true,
            });
        }
        // A mod can consist only of configurations that already exist.
        let preserved_only = selected.is_empty()
            && entries.is_empty()
            && plan
                .files
                .iter()
                .any(|file| file.status == PlanStatus::Preserved)
            && plan.files.iter().all(|file| file.excluded);
        if selected.is_empty() && entries.is_empty() {
            if !skipped.is_empty()
                || plan
                    .files
                    .iter()
                    .any(|file| file.status == PlanStatus::Resolved)
            {
                remember_skips(&connection, &request.mod_id, &skipped)?;
                return Ok(DeploymentResult {
                    hard_links: 0,
                    copies: 0,
                    symlinks: 0,
                    removed: 0,
                });
            }
            if plan.files.iter().any(|file| {
                file.status == PlanStatus::Edited
                    && choices
                        .get(&paths::key(&PathBuf::from(&file.destination)))
                        .is_some_and(|choice| choice.action == Resolution::Keep)
            }) {
                return Ok(DeploymentResult {
                    hard_links: 0,
                    copies: 0,
                    symlinks: 0,
                    removed: 0,
                });
            }
            if !preserved_only {
                return Err(deployment("no files remain to deploy"));
            }
        }
        for directory in &plan.directories {
            create_parents(&game, &format!("{directory}/.modmanager-dir"))?;
            fs::create_dir_all(game.join(paths::relative(directory)?))?;
        }
        let mut journal = Journal {
            action: "deploy".into(),
            game: game.to_string_lossy().into_owned(),
            staging: staging.to_string_lossy().into_owned(),
            entries,
        };
        let journal_id = insert_journal(&connection, &journal)?;
        let mut unchanged_owners = HashMap::new();
        let result = (|| {
            for index in 0..selected.len() {
                let (record, item, _) = &selected[index];
                let entry = journal.entries[index].clone();
                let destination = game.join(paths::relative(&record.destination)?);
                if paths::config_for(&record.destination, record.config_override)
                    && config_exists(&game, &record.destination)?
                {
                    continue;
                }
                if destination.exists()
                    && item.existing_hash == Some(record.sha256.clone())
                    && !matches!(item.status, PlanStatus::Unowned | PlanStatus::Edited)
                {
                    let current_owner = owner(&connection, &record.destination)?;
                    if current_owner.as_ref().is_none_or(|owner| {
                        owner.mod_id == request.mod_id
                            && (owner.mode == "symlink") == (item.mode == Mode::Symlink)
                    }) {
                        if hash(&destination)? != record.sha256 {
                            return Err(deployment(format!(
                                "{} changed after review; refresh the plan",
                                record.destination
                            )));
                        }
                        unchanged_owners.insert(record.destination.clone(), current_owner);
                        continue;
                    }
                }
                if let Some((path, expected)) = &entry.rollback_backup {
                    let backup_path = staging.join(path);
                    fs::create_dir_all(
                        backup_path
                            .parent()
                            .ok_or_else(|| deployment("invalid backup folder"))?,
                    )?;
                    fs::copy(&destination, &backup_path)?;
                    if hash(&backup_path)? != *expected {
                        return Err(deployment("backup changed during creation"));
                    }
                }
                create_parents(&game, &record.destination)?;
                let staged = staging.join(paths::relative(&entry.staged)?);
                journal.entries[index].changed = true;
                update_journal(&connection, journal_id, index, &journal.entries[index])?;
                if destination.exists() {
                    remove_target(&destination, Some(&staged))?;
                }
                let mode = place(&staged, &destination, &item.mode)?;
                journal.entries[index].mode = Some(mode);
                update_journal(&connection, journal_id, index, &journal.entries[index])?;
                if hash(&destination)? != entry.staged_hash {
                    return Err(deployment(format!(
                        "{} does not match the staged file after deployment",
                        record.destination
                    )));
                }
            }
            for index in selected.len()..journal.entries.len() {
                let entry = journal.entries[index].clone();
                let target = game.join(paths::relative(&entry.destination)?);
                if entry
                    .previous_hash
                    .as_ref()
                    .is_some_and(|hash| hash != &entry.staged_hash)
                    && let Some((path, expected)) = &entry.backup
                {
                    let backup = staging.join(path);
                    fs::create_dir_all(
                        backup
                            .parent()
                            .ok_or_else(|| deployment("invalid backup folder"))?,
                    )?;
                    fs::copy(&target, &backup)?;
                    if hash(&backup)? != *expected {
                        return Err(deployment("edited backup changed during creation"));
                    }
                }
                journal.entries[index].changed = true;
                update_journal(&connection, journal_id, index, &journal.entries[index])?;
                if target.exists() {
                    remove_target(
                        &target,
                        Some(&staging.join(paths::relative(&entry.staged)?)),
                    )?;
                }
                if let Some((path, expected)) = &entry.backup {
                    if entry.previous_hash.is_none()
                        || entry.previous_hash.as_ref() == Some(&entry.staged_hash)
                    {
                        let backup = resolve_backup(&staging, &entry.destination, path, expected)?;
                        create_parents(&game, &entry.destination)?;
                        fs::copy(&backup, &target)?;
                    }
                } else {
                    prune_parents(&game, &target)?;
                }
                update_journal(&connection, journal_id, index, &journal.entries[index])?;
            }
            let transaction = connection.unchecked_transaction()?;
            remember_skips(&transaction, &request.mod_id, &skipped)?;
            for ((record, item, _), entry) in selected.iter().zip(journal.entries.iter()) {
                // Configurations belong to the user once they are deployed.
                if paths::config_for(&record.destination, record.config_override) {
                    continue;
                }
                if !entry.changed {
                    if item.status == PlanStatus::Ready
                        && item.existing_hash.as_deref() == Some(record.sha256.as_str())
                        && let Some(current_owner) = match unchanged_owners.get(&record.destination)
                        {
                            Some(current_owner) => current_owner.clone(),
                            None => owner(&connection, &record.destination)?,
                        }
                        && current_owner.mod_id == request.mod_id
                        && current_owner.version != request.version
                    {
                        transaction.execute("UPDATE file_ownership SET version_file_id=?1 WHERE profile_id=(SELECT id FROM active_profile) AND destination=?2 COLLATE NOCASE", params![record.id, record.destination])?;
                    }
                    continue;
                }
                if matches!(item.status, PlanStatus::OtherMod | PlanStatus::Resolved) {
                    let prior = owner(&transaction, &record.destination)?;
                    if let Some(prior) = prior {
                        let prior_file = transaction.query_row("SELECT f.id,o.backup_id FROM file_ownership o JOIN version_files f ON f.id=o.version_file_id WHERE o.profile_id=(SELECT id FROM active_profile) AND o.destination=?1 COLLATE NOCASE", [&record.destination], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?)))?;
                        transaction.execute("DELETE FROM ownership_priority WHERE profile_id=(SELECT id FROM active_profile) AND destination=?1 COLLATE NOCASE AND mod_id=?2", params![record.destination, request.mod_id])?;
                        transaction.execute("INSERT INTO ownership_priority (profile_id,destination,mod_id,overrider_mod_id,version_file_id,backup_id,restore) VALUES ((SELECT id FROM active_profile),?1,?2,?3,?4,?5,1) ON CONFLICT(profile_id,destination,mod_id) DO UPDATE SET overrider_mod_id=excluded.overrider_mod_id,version_file_id=excluded.version_file_id,backup_id=excluded.backup_id,restore=1", params![record.destination, prior.mod_id, request.mod_id, prior_file.0, prior_file.1])?;
                    }
                }
                let backup_id = if let Some((path, sha256)) = &entry.backup {
                    let existing = transaction
                        .query_row(
                            "SELECT id FROM backups WHERE backup_path = ?1",
                            [path],
                            |row| row.get::<_, i64>(0),
                        )
                        .optional()?;
                    if let Some(id) = existing {
                        Some(id)
                    } else {
                        Some(transaction.query_row("INSERT INTO backups (profile_id, destination, backup_path, sha256) VALUES ((SELECT id FROM active_profile), ?1, ?2, ?3) RETURNING id", params![record.destination, path, sha256], |row| row.get::<_, i64>(0))?)
                    }
                } else {
                    None
                };
                let mode = match entry.mode {
                    Some(Mode::HardLink | Mode::HardLinkOnly) => "hard_link",
                    Some(Mode::Symlink) => "symlink",
                    _ => "copy",
                };
                transaction.execute("INSERT INTO file_ownership (profile_id, version_file_id, destination, staged_sha256, deployment_mode, backup_id) VALUES ((SELECT id FROM active_profile), ?1, ?2, ?3, ?4, ?5) ON CONFLICT(profile_id, destination) DO UPDATE SET version_file_id=excluded.version_file_id, staged_sha256=excluded.staged_sha256, deployment_mode=excluded.deployment_mode, backup_id=excluded.backup_id", params![record.id, record.destination, record.sha256, mode, backup_id])?;
            }
            for entry in journal
                .entries
                .iter()
                .filter(|entry| entry.remove && entry.changed)
            {
                if let Some((path, sha256)) = &entry.backup {
                    let exists = transaction
                        .query_row("SELECT 1 FROM backups WHERE backup_path=?1", [path], |_| {
                            Ok(())
                        })
                        .optional()?
                        .is_some();
                    if !exists {
                        transaction.execute("INSERT INTO backups (profile_id, destination, backup_path, sha256) VALUES ((SELECT id FROM active_profile), ?1, ?2, ?3)", params![entry.destination, path, sha256])?;
                    }
                }
                transaction.execute("DELETE FROM file_ownership WHERE profile_id=(SELECT id FROM active_profile) AND destination=?1 COLLATE NOCASE", [&entry.destination])?;
            }
            let prior = transaction.query_row("SELECT d.version_id FROM deployments d JOIN mod_versions v ON v.id=d.version_id WHERE d.profile_id=(SELECT id FROM active_profile) AND v.mod_id=?1 AND d.status='enabled' AND d.version_id<>?2 LIMIT 1", params![request.mod_id, version_id], |row| row.get::<_, i64>(0)).optional()?;
            transaction.execute("UPDATE deployments SET status='disabled', updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE profile_id=(SELECT id FROM active_profile) AND version_id IN (SELECT id FROM mod_versions WHERE mod_id=?1 AND id<>?2)", params![request.mod_id, version_id])?;
            let owns_files: bool = transaction.query_row("SELECT EXISTS(SELECT 1 FROM file_ownership o JOIN version_files f ON f.id=o.version_file_id JOIN mod_versions v ON v.id=f.version_id WHERE o.profile_id=(SELECT id FROM active_profile) AND v.mod_id=?1)", [&request.mod_id], |row| row.get(0))?;
            let enabled = !selected.is_empty() || owns_files || preserved_only;
            let status = if enabled { "enabled" } else { "disabled" };
            transaction.execute("INSERT INTO deployments (profile_id, version_id, status) VALUES ((SELECT id FROM active_profile), ?1, ?2) ON CONFLICT(profile_id, version_id) DO UPDATE SET status=excluded.status, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')", params![version_id, status])?;
            if enabled {
                transaction.execute("INSERT INTO profile_selections (profile_id,mod_id,version) VALUES ((SELECT id FROM active_profile),?1,?2) ON CONFLICT(profile_id,mod_id) DO UPDATE SET version=excluded.version", params![request.mod_id, request.version])?;
            } else {
                transaction.execute("DELETE FROM profile_selections WHERE profile_id=(SELECT id FROM active_profile) AND mod_id=?1", [&request.mod_id])?;
            }
            let action = if prior.is_some_and(|id| id > version_id) {
                "mod_rolled_back"
            } else if enabled {
                "mod_enabled"
            } else {
                "mod_disabled"
            };
            if enabled {
                let merged = super::mod_settings::merge_deployed(
                    &transaction,
                    &request.mod_id,
                    &request.version,
                )?;
                if !merged.is_empty() {
                    transaction.execute("INSERT INTO history (profile_id, mod_id, action, detail) VALUES ((SELECT id FROM active_profile), ?1, 'mod_settings_merged', ?2)", params![request.mod_id, format!("Added new configuration defaults and comments: {}", merged.join(", "))])?;
                }
            }
            transaction.execute(
                "INSERT INTO history (profile_id, mod_id, action, detail) VALUES ((SELECT id FROM active_profile), ?1, ?2, ?3)",
                params![
                    request.mod_id,
                    action,
                    format!(
                        "{} {} {}",
                        if enabled { "Enabled" } else { "Disabled" },
                        request.mod_id,
                        request.version
                    )
                ],
            )?;
            finish_journal(&transaction, journal_id, "completed")?;
            transaction.commit()?;
            Ok(())
        })();
        if let Err(error) = result {
            log::warn!(
                "rolling back {} of {}: {error}",
                journal.action,
                request.mod_id
            );
            if let Err(recovery) = rollback(&connection, journal_id, &journal) {
                return Err(deployment(format!(
                    "{error}; recovery also failed: {recovery}"
                )));
            }
            return Err(error);
        }
        Ok(DeploymentResult {
            hard_links: journal
                .entries
                .iter()
                .filter(|entry| {
                    entry.changed && matches!(entry.mode, Some(Mode::HardLink | Mode::HardLinkOnly))
                })
                .count(),
            copies: journal
                .entries
                .iter()
                .filter(|entry| entry.changed && entry.mode == Some(Mode::Copy))
                .count(),
            symlinks: journal
                .entries
                .iter()
                .filter(|entry| entry.changed && entry.mode == Some(Mode::Symlink))
                .count(),
            removed: journal
                .entries
                .iter()
                .filter(|entry| entry.changed && entry.remove)
                .count(),
        })
    }

    pub fn disable_mod(&self, mod_id: String, keep_edits: bool) -> Result<(), CoreError> {
        self.disable_mod_inner(mod_id.clone(), keep_edits, false)?;
        self.connect()?.execute("DELETE FROM profile_selections WHERE profile_id=(SELECT id FROM active_profile) AND mod_id=?1", [&mod_id])?;
        Ok(())
    }

    pub(super) fn disable_mod_inner(
        &self,
        mod_id: String,
        keep_edits: bool,
        switching: bool,
    ) -> Result<(), CoreError> {
        paths::id(&mod_id)?;
        let _critical = self.begin_critical_operation()?;
        let operation = self.begin_operation()?;
        let connection = self.connect()?;
        let latest: Option<(i64, bool)> = connection.query_row("SELECT v.id, EXISTS(SELECT 1 FROM deployments d WHERE d.profile_id=(SELECT id FROM active_profile) AND d.version_id=v.id AND d.status='disabled') FROM mod_versions v WHERE v.mod_id=?1 ORDER BY v.imported_at DESC, v.id DESC LIMIT 1", [&mod_id], |row| Ok((row.get(0)?, row.get(1)?))).optional()?;
        let (latest, already_disabled) =
            latest.ok_or_else(|| deployment("this mod has no staged versions"))?;
        let deployed: bool = connection.query_row("SELECT EXISTS(SELECT 1 FROM deployments d JOIN mod_versions v ON v.id=d.version_id WHERE d.profile_id=(SELECT id FROM active_profile) AND d.status='enabled' AND v.mod_id=?1) OR EXISTS(SELECT 1 FROM file_ownership o JOIN version_files f ON f.id=o.version_file_id JOIN mod_versions v ON v.id=f.version_id WHERE o.profile_id=(SELECT id FROM active_profile) AND v.mod_id=?1)", [&mod_id], |row| row.get(0))?;
        if !deployed && !already_disabled {
            let transaction = connection.unchecked_transaction()?;
            if !switching {
                transaction.execute(
                    "DELETE FROM ownership_priority WHERE profile_id=(SELECT id FROM active_profile) AND mod_id=?1",
                    [&mod_id],
                )?;
            }
            transaction.execute("INSERT INTO deployments (profile_id,version_id,status) VALUES ((SELECT id FROM active_profile),?1,'disabled') ON CONFLICT(profile_id,version_id) DO UPDATE SET status='disabled', updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')", [latest])?;
            transaction.execute("INSERT INTO history (profile_id,mod_id,action,detail) VALUES ((SELECT id FROM active_profile),?1,'mod_disabled','Disabled; staged versions were retained')", [&mod_id])?;
            transaction.commit()?;
            return Ok(());
        }
        if !switching {
            connection.execute(
                "DELETE FROM ownership_priority WHERE profile_id=(SELECT id FROM active_profile) AND mod_id=?1",
                [&mod_id],
            )?;
        }
        release_configs(&connection)?;
        let (game, staging) = roots(&connection)?;
        let mut query = connection.prepare("SELECT o.destination, o.staged_sha256, v.payload_path, f.relative_path, b.backup_path, b.sha256, f.config_override FROM file_ownership o JOIN version_files f ON f.id=o.version_file_id JOIN mod_versions v ON v.id=f.version_id JOIN mods m ON m.id=v.mod_id LEFT JOIN backups b ON b.id=o.backup_id WHERE o.profile_id=(SELECT id FROM active_profile) AND m.id=?1")?;
        let rows = query.query_map([&mod_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<bool>>(6)?,
            ))
        })?;
        let mut entries = Vec::new();
        for row in rows {
            let (destination, sha256, payload, relative, backup_path, backup_hash, config_override) =
                row?;
            if paths::config_for(&destination, config_override) {
                continue;
            }
            let current = existing(&game, &destination)?;
            if current.as_ref().is_some_and(|value| value != &sha256) && !keep_edits {
                return Err(deployment(format!(
                    "{destination} was edited; keep edits explicitly or cancel disable"
                )));
            }
            let backup = match (backup_path, backup_hash) {
                (Some(path), Some(hash)) => Some((path, hash)),
                _ => None,
            };
            entries.push(RecoveryEntry {
                destination,
                staged: format!("{payload}/{relative}"),
                staged_hash: sha256,
                previous_hash: current,
                backup,
                rollback_backup: None,
                mode: None,
                restore: true,
                changed: false,
                remove: false,
            });
        }
        let enabled: bool = connection.query_row("SELECT EXISTS(SELECT 1 FROM deployments d JOIN mod_versions v ON v.id=d.version_id WHERE d.profile_id=(SELECT id FROM active_profile) AND d.status='enabled' AND v.mod_id=?1)", [&mod_id], |row| row.get(0))?;
        if entries.is_empty() && !enabled {
            return Err(deployment("this mod has no deployed files"));
        }
        for entry in &entries {
            if !(keep_edits
                && entry
                    .previous_hash
                    .as_ref()
                    .is_some_and(|value| value != &entry.staged_hash))
                && let Some((path, expected)) = &entry.backup
            {
                resolve_backup(&staging, &entry.destination, path, expected)?;
            }
        }
        let mut journal = Journal {
            action: "disable".into(),
            game: game.to_string_lossy().into_owned(),
            staging: staging.to_string_lossy().into_owned(),
            entries,
        };
        let journal_id = insert_journal(&connection, &journal)?;
        let result = (|| {
            for index in 0..journal.entries.len() {
                let entry = journal.entries[index].clone();
                let target = game.join(paths::relative(&entry.destination)?);
                if !(keep_edits
                    && entry
                        .previous_hash
                        .as_ref()
                        .is_some_and(|value| value != &entry.staged_hash))
                    && let Some((backup, expected)) = &entry.backup
                {
                    resolve_backup(&staging, &entry.destination, backup, expected)?;
                }
                if entry
                    .previous_hash
                    .as_ref()
                    .is_some_and(|value| value != &entry.staged_hash)
                {
                    if !keep_edits {
                        return Err(deployment(format!(
                            "{} changed during disable",
                            entry.destination
                        )));
                    }
                    let backup = format!(
                        "backups/{}/{}",
                        Uuid::new_v4(),
                        Path::new(&entry.destination)
                            .file_name()
                            .and_then(|name| name.to_str())
                            .ok_or_else(|| deployment("invalid backup filename"))?
                    );
                    let backup_path = staging.join(&backup);
                    fs::create_dir_all(
                        backup_path
                            .parent()
                            .ok_or_else(|| deployment("invalid backup folder"))?,
                    )?;
                    fs::copy(&target, &backup_path)?;
                    let backup_hash = hash(&backup_path)?;
                    journal.entries[index].backup = Some((backup.clone(), backup_hash.clone()));
                    journal.entries[index].restore = false;
                    journal.entries[index].changed = true;
                    update_journal(&connection, journal_id, index, &journal.entries[index])?;
                    continue;
                }
                let target_exists = target.exists();
                if !target_exists && entry.backup.is_none() {
                    continue;
                }
                if target_exists {
                    let current = existing(&game, &entry.destination)?;
                    if current != entry.previous_hash {
                        if current.is_none() && entry.backup.is_none() {
                            continue;
                        }
                        if !keep_edits {
                            return Err(deployment(format!(
                                "{} changed during disable",
                                entry.destination
                            )));
                        }
                        if current.is_some() {
                            return Err(deployment(format!(
                                "{} changed during disable; retry to keep the edited file",
                                entry.destination
                            )));
                        }
                    }
                    let staged = staging.join(paths::relative(&entry.staged)?);
                    if !staged.try_exists()? {
                        let backup = format!(
                            "backups/{}/{}",
                            Uuid::new_v4(),
                            Path::new(&entry.destination)
                                .file_name()
                                .and_then(|name| name.to_str())
                                .ok_or_else(|| deployment("invalid recovery filename"))?
                        );
                        let backup_path = staging.join(&backup);
                        fs::create_dir_all(
                            backup_path
                                .parent()
                                .ok_or_else(|| deployment("invalid recovery folder"))?,
                        )?;
                        fs::copy(&target, &backup_path)?;
                        let expected = hash(&backup_path)?;
                        journal.entries[index].rollback_backup = Some((backup, expected));
                        update_journal(&connection, journal_id, index, &journal.entries[index])?;
                    }
                }
                journal.entries[index].changed = true;
                update_journal(&connection, journal_id, index, &journal.entries[index])?;
                if target_exists {
                    remove_target(
                        &target,
                        Some(&staging.join(paths::relative(&entry.staged)?)),
                    )?;
                }
                if let Some((backup, expected)) = &entry.backup {
                    let backup_path =
                        resolve_backup(&staging, &entry.destination, backup, expected)?;
                    create_parents(&game, &entry.destination)?;
                    fs::copy(&backup_path, &target)?;
                } else {
                    prune_parents(&game, &target)?;
                }
                update_journal(&connection, journal_id, index, &journal.entries[index])?;
            }
            let transaction = connection.unchecked_transaction()?;
            for entry in &journal.entries {
                if !entry.restore
                    && let Some((path, hash)) = &entry.backup
                {
                    transaction.execute("INSERT INTO backups (profile_id, destination, backup_path, sha256) VALUES ((SELECT id FROM active_profile), ?1, ?2, ?3)", params![entry.destination, path, hash])?;
                }
                transaction.execute("DELETE FROM file_ownership WHERE profile_id=(SELECT id FROM active_profile) AND destination=?1 COLLATE NOCASE", [&entry.destination])?;
            }
            transaction.execute("UPDATE deployments SET status='disabled', updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE profile_id=(SELECT id FROM active_profile) AND version_id IN (SELECT id FROM mod_versions WHERE mod_id=?1)", [&mod_id])?;
            transaction.execute("INSERT INTO history (profile_id, mod_id, action, detail) VALUES ((SELECT id FROM active_profile), ?1, 'mod_disabled', ?2)", params![mod_id, if keep_edits { "Disabled; edited files were retained" } else { "Disabled; original files restored where available" }])?;
            finish_journal(&transaction, journal_id, "completed")?;
            transaction.commit()?;
            for entry in &journal.entries {
                if let Some((path, _)) = &entry.rollback_backup {
                    let path = staging.join(path);
                    if let Err(error) = fs::remove_file(&path)
                        && error.kind() != std::io::ErrorKind::NotFound
                    {
                        log::warn!(
                            "could not clean disable recovery copy {}: {error}",
                            path.display()
                        );
                    }
                    if let Some(parent) = path.parent()
                        && let Err(error) = fs::remove_dir(parent)
                        && !matches!(
                            error.kind(),
                            std::io::ErrorKind::NotFound | std::io::ErrorKind::DirectoryNotEmpty
                        )
                    {
                        log::warn!(
                            "could not clean disable recovery folder {}: {error}",
                            parent.display()
                        );
                    }
                }
            }
            Ok(())
        })();
        if let Err(error) = result {
            log::warn!("rolling back {} of {mod_id}: {error}", journal.action);
            if let Err(recovery) = rollback(&connection, journal_id, &journal) {
                return Err(deployment(format!(
                    "{error}; recovery also failed: {recovery}"
                )));
            }
            return Err(error);
        }
        drop(operation);
        let restored = if switching {
            Vec::new()
        } else {
            self.restore_priorities(&mod_id, &journal.entries)?
        };
        if !restored.is_empty() {
            log::info!("restored previous ownership for {}", restored.join(", "));
        }
        Ok(())
    }

    fn restore_priorities(
        &self,
        mod_id: &str,
        entries: &[RecoveryEntry],
    ) -> Result<Vec<String>, CoreError> {
        let connection = self.connect()?;
        let mods = Self::basic_mods_connection(&connection)?;
        let conflicts = super::ownership::conflicts(&connection, &mods)?;
        let mut query = connection.prepare("SELECT p.destination,p.mod_id,p.version_file_id FROM ownership_priority p WHERE p.profile_id=(SELECT id FROM active_profile) AND p.overrider_mod_id=?1 AND p.restore=1")?;
        let candidates = query
            .query_map([mod_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(query);
        let mut targets: HashMap<String, (String, Vec<String>)> = HashMap::new();
        for (destination, prior_id, _file) in candidates {
            if !entries.iter().any(|entry| {
                paths::key(&PathBuf::from(&entry.destination))
                    == paths::key(&PathBuf::from(&destination))
                    && entry.restore
                    && entry.changed
            }) {
                continue;
            }
            let Some(prior) = mods
                .iter()
                .find(|item| item.id == prior_id && item.status == "enabled")
            else {
                continue;
            };
            if conflicts.iter().any(|conflict| {
                paths::key(&PathBuf::from(&conflict.destination))
                    == paths::key(&PathBuf::from(&destination))
                    && conflict.claimants.iter().any(|claim| {
                        claim.mod_id != prior_id
                            && claim.mod_id != mod_id
                            && !conflict.resolved_claimants.contains(&claim.mod_id)
                    })
            }) {
                continue;
            }
            let version_id = version_record(&connection, &prior.id, &prior.version)?.0;
            let matcher = super::exclusions::matcher(&connection, &prior.id)?;
            let claim = connection.query_row("SELECT relative_path,explicit_destination,exclusion_override FROM version_files WHERE version_id=?1 AND destination=?2 COLLATE NOCASE AND explicit_exclusion=0", params![version_id, destination], |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?, row.get::<_, bool>(2)?))).optional()?;
            if claim.is_none_or(|(relative, explicit, override_exclusion)| {
                (!explicit
                    && !override_exclusion
                    && super::exclusions::automatic(&relative).is_some())
                    || matcher.is_match(&destination)
            }) {
                continue;
            }
            targets
                .entry(prior.id.clone())
                .or_insert_with(|| (prior.version.clone(), Vec::new()))
                .1
                .push(destination);
        }
        for (id, (version, destinations)) in &targets {
            let plan = self.plan_deployment(id.clone(), version.clone())?;
            let resolutions = plan
                .files
                .iter()
                .filter(|file| {
                    destinations.iter().any(|destination| {
                        paths::key(&PathBuf::from(destination))
                            == paths::key(&PathBuf::from(&file.destination))
                    }) && matches!(file.status, PlanStatus::Unowned)
                })
                .map(|file| ConflictChoice {
                    destination: file.destination.clone(),
                    action: Resolution::BackupReplace,
                    observed_hash: file.existing_hash.clone(),
                })
                .collect();
            self.apply_deployment_filtered(
                ApplyRequest {
                    mod_id: id.clone(),
                    version: version.clone(),
                    resolutions,
                },
                Some(destinations),
            )?;
        }
        connection.execute(
            "DELETE FROM ownership_priority WHERE profile_id=(SELECT id FROM active_profile) AND overrider_mod_id=?1",
            [mod_id],
        )?;
        Ok(targets.into_keys().collect())
    }
}

fn deployment(message: impl Into<String>) -> CoreError {
    CoreError::Deployment(message.into())
}

fn remember_skips(
    connection: &Connection,
    mod_id: &str,
    skipped: &[(String, i64, String)],
) -> Result<(), CoreError> {
    for (destination, file, owner) in skipped {
        connection.execute("DELETE FROM ownership_priority WHERE profile_id=(SELECT id FROM active_profile) AND destination=?1 COLLATE NOCASE AND mod_id=?2 AND overrider_mod_id=?3", params![destination, owner, mod_id])?;
        connection.execute("INSERT INTO ownership_priority (profile_id,destination,mod_id,overrider_mod_id,version_file_id,restore) VALUES ((SELECT id FROM active_profile),?1,?2,?3,?4,0) ON CONFLICT(profile_id,destination,mod_id) DO UPDATE SET overrider_mod_id=excluded.overrider_mod_id,version_file_id=excluded.version_file_id,restore=0", params![destination, mod_id, owner, file])?;
    }
    Ok(())
}

fn roots(connection: &Connection) -> Result<(PathBuf, PathBuf), CoreError> {
    let (game, staging): (Option<String>, Option<String>) = connection.query_row(
        "SELECT game_path, staging_path FROM profile_paths WHERE profile_id=(SELECT id FROM active_profile)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let game = game.ok_or_else(|| deployment("choose a game folder in Settings"))?;
    let staging = staging.ok_or_else(|| deployment("choose a staging folder in Settings"))?;
    let game = PathBuf::from(game);
    let staging = PathBuf::from(staging);
    if !game.is_dir() || !staging.is_dir() {
        return Err(deployment("a selected folder is no longer available"));
    }
    Ok((game, staging))
}

fn version_record(
    connection: &Connection,
    id: &str,
    version: &str,
) -> Result<(i64, String), CoreError> {
    connection
        .query_row(
            "SELECT id, payload_path FROM mod_versions WHERE mod_id=?1 AND version=?2",
            params![id, version],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| deployment("this mod version has not been staged"))
}

fn files(connection: &Connection, version: i64) -> Result<Vec<FileRecord>, CoreError> {
    let mut query = connection.prepare("SELECT id, relative_path, destination, sha256, explicit_destination, exclusion_override, config_override FROM version_files WHERE version_id=?1 AND destination IS NOT NULL ORDER BY destination")?;
    let rows = query.query_map([version], |row| {
        Ok(FileRecord {
            id: row.get(0)?,
            relative: row.get(1)?,
            destination: row.get(2)?,
            sha256: row.get(3)?,
            explicit: row.get(4)?,
            exclusion_override: row.get(5)?,
            config_override: row.get(6)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
}

fn verify_deployment(
    connection: &Connection,
    mod_id: &str,
    version: &str,
) -> Result<Vec<String>, CoreError> {
    let (game, staging) = roots(connection)?;
    let (version_id, payload) = version_record(connection, mod_id, version)?;
    let records = files(connection, version_id)?;
    let exclusions = super::exclusions::matcher(connection, mod_id)?;
    let mut issues = Vec::new();
    let mut destinations = std::collections::HashSet::new();
    for record in records {
        destinations.insert(paths::key(&PathBuf::from(&record.destination)));
        if paths::config_for(&record.destination, record.config_override) {
            continue;
        }
        let automatic = if !record.explicit {
            super::exclusions::automatic(&record.destination)
        } else {
            None
        };
        if automatic.is_some()
            || (!record.exclusion_override && exclusions.is_match(&record.destination))
        {
            continue;
        }
        let owner = owner(connection, &record.destination)?;
        let current = match inspect_destination(
            connection,
            &game,
            &record.destination,
            mod_id,
            version,
            None,
            owner.as_ref(),
        ) {
            Ok((PlanStatus::Unsafe | PlanStatus::Edited, _, _, detail)) => {
                issues.push(format!("{}: {detail}", record.destination));
                continue;
            }
            Ok((_, _, current, _)) => current,
            Err(error) => {
                issues.push(format!("{}: {error}", record.destination));
                continue;
            }
        };
        let staged = staging
            .join(paths::relative(&payload)?)
            .join(paths::relative(&record.relative)?);
        match fs::symlink_metadata(&staged) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
                issues.push(format!(
                    "{}: staged file is not a regular file",
                    record.destination
                ));
                continue;
            }
            Ok(_) => {
                let target = game.join(paths::relative(&record.destination)?);
                let linked = owner
                    .as_ref()
                    .is_some_and(|owner| owner.mod_id == mod_id && hard_link_mode(&owner.mode))
                    && same_hard_link(&staged, &target);
                let staged_hash = if linked { current.clone() } else { None };
                let staged_hash = if let Some(hash) = staged_hash {
                    hash
                } else {
                    hash(&staged)?
                };
                if staged_hash != record.sha256 {
                    issues.push(format!(
                        "{}: staged file does not match its recorded hash",
                        record.destination
                    ));
                    continue;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                issues.push(format!("{}: staged file is missing", record.destination));
                continue;
            }
            Err(error) => return Err(error.into()),
        }
        if let Some(owner) = owner {
            if owner.mod_id != mod_id {
                if super::ownership::resolved(
                    connection,
                    &record.destination,
                    mod_id,
                    &owner.mod_id,
                )? && current.as_ref() == Some(&owner.hash)
                {
                    continue;
                }
                issues.push(format!("{}: owned by {}", record.destination, owner.mod_id));
                continue;
            }
            if owner.version != version {
                issues.push(format!(
                    "{}: owned by version {} instead of {version}",
                    record.destination, owner.version
                ));
                continue;
            }
            if owner.hash != record.sha256 {
                issues.push(format!(
                    "{}: ownership does not match the staged version",
                    record.destination
                ));
                continue;
            }
            if owner.mode == "symlink" {
                let target = game.join(paths::relative(&record.destination)?);
                if fs::symlink_metadata(&target)
                    .is_ok_and(|metadata| !metadata.file_type().is_symlink())
                {
                    issues.push(format!(
                        "{}: managed symbolic link was replaced by a regular file",
                        record.destination
                    ));
                    continue;
                }
            }
        } else {
            issues.push(format!(
                "{}: {}no managed ownership was recorded",
                record.destination,
                if current.is_none() {
                    "managed file is missing; "
                } else {
                    ""
                }
            ));
            continue;
        }
        match current {
            None => issues.push(format!("{}: managed file is missing", record.destination)),
            Some(hash) if hash != record.sha256 => issues.push(format!(
                "{}: deployed file does not match the staged file",
                record.destination
            )),
            _ => {}
        }
    }
    for stale in stale_owned(connection, mod_id)? {
        if paths::config_for(&stale.destination, stale.config_override)
            || destinations.contains(&paths::key(&PathBuf::from(&stale.destination)))
        {
            continue;
        }
        if existing(&game, &stale.destination)?.is_some() {
            issues.push(format!(
                "{}: managed file belongs to a different version",
                stale.destination
            ));
        }
    }
    let loader = connection
        .query_row("SELECT loader FROM mods WHERE id=?1", [mod_id], |row| {
            row.get::<_, bool>(0)
        })
        .optional()?
        .unwrap_or(false);
    if loader {
        let mut directory = game.to_path_buf();
        for component in ["scripts", "lib"] {
            directory.push(component);
            match fs::symlink_metadata(&directory) {
                Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                    issues.push("scripts/lib: required directory is not a regular folder".into());
                    break;
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    issues.push("scripts/lib: required directory is missing".into());
                    break;
                }
                Err(error) => return Err(error.into()),
            }
        }
    }
    Ok(issues)
}

fn config_exists(game: &Path, destination: &str) -> Result<bool, CoreError> {
    match fs::symlink_metadata(game.join(paths::relative(destination)?)) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Hands configurations deployed by earlier versions over to the user. Those
/// versions linked them to the read-only staged file, which stopped mods from
/// saving settings or changed the staged copy.
fn release_configs(connection: &Connection) -> Result<(), CoreError> {
    let (game, staging) = roots(connection)?;
    let mut query = connection.prepare("SELECT o.id, o.destination, o.deployment_mode, v.payload_path || '/' || f.relative_path, f.config_override FROM file_ownership o JOIN version_files f ON f.id=o.version_file_id JOIN mod_versions v ON v.id=f.version_id WHERE o.profile_id=(SELECT id FROM active_profile)")?;
    let owned = query
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<bool>>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (id, destination, mode, staged, config_override) in owned {
        if !paths::config_for(&destination, config_override) {
            continue;
        }
        let target = game.join(paths::relative(&destination)?);
        let staged = staging.join(paths::relative(&staged)?);
        if mode != "copy"
            && let Err(error) = detach_config(&target, &staged)
        {
            // It may be open in the game; the next operation tries again.
            log::warn!("could not separate {destination} from its staged file: {error}");
            continue;
        }
        connection.execute("DELETE FROM file_ownership WHERE id=?1", [id])?;
    }
    Ok(())
}

/// Replaces a linked configuration with a separate, writable copy.
fn detach_config(target: &Path, staged: &Path) -> std::io::Result<()> {
    if !target.is_file() {
        return Ok(());
    }
    let mut copy = target.as_os_str().to_owned();
    copy.push(format!(".{}.tmp", Uuid::new_v4()));
    let copy = PathBuf::from(copy);
    let result = (|| {
        fs::copy(target, &copy)?;
        set_readonly(&copy, false)?;
        // A hard link shares this attribute with the staged file.
        if !fs::symlink_metadata(target)?.file_type().is_symlink() {
            set_readonly(target, false)?;
        }
        fs::rename(&copy, target)
    })();
    if staged.is_file() {
        set_readonly(staged, true)?;
    }
    if result.is_err() && copy.exists() {
        fs::remove_file(&copy)?;
    }
    result
}

fn owner(connection: &Connection, destination: &str) -> Result<Option<Owner>, CoreError> {
    connection.query_row("SELECT m.id, v.version, o.staged_sha256, b.backup_path, b.sha256, o.deployment_mode, v.payload_path || '/' || f.relative_path FROM file_ownership o JOIN version_files f ON f.id=o.version_file_id JOIN mod_versions v ON v.id=f.version_id JOIN mods m ON m.id=v.mod_id LEFT JOIN backups b ON b.id=o.backup_id WHERE o.profile_id=(SELECT id FROM active_profile) AND o.destination=?1 COLLATE NOCASE", [destination], |row| {
        let backup = match (row.get::<_, Option<String>>(3)?, row.get::<_, Option<String>>(4)?) { (Some(path), Some(hash)) => Some((path, hash)), _ => None };
        Ok(Owner { mod_id: row.get(0)?, version: row.get(1)?, hash: row.get(2)?, backup, mode: row.get(5)?, staged: row.get(6)? })
    }).optional().map_err(CoreError::from)
}

fn stale_owned(connection: &Connection, mod_id: &str) -> Result<Vec<StaleFile>, CoreError> {
    let mut query = connection.prepare("SELECT o.destination, v.payload_path, f.relative_path, o.staged_sha256, b.backup_path, b.sha256, f.config_override FROM file_ownership o JOIN version_files f ON f.id=o.version_file_id JOIN mod_versions v ON v.id=f.version_id LEFT JOIN backups b ON b.id=o.backup_id WHERE o.profile_id=(SELECT id FROM active_profile) AND v.mod_id=?1")?;
    let rows = query.query_map([mod_id], |row| {
        let backup = match (
            row.get::<_, Option<String>>(4)?,
            row.get::<_, Option<String>>(5)?,
        ) {
            (Some(path), Some(hash)) => Some((path, hash)),
            _ => None,
        };
        Ok(StaleFile {
            destination: row.get(0)?,
            staged: format!("{}/{}", row.get::<_, String>(1)?, row.get::<_, String>(2)?),
            staged_hash: row.get(3)?,
            backup,
            config_override: row.get(6)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
}

fn inspect_destination(
    connection: &Connection,
    game: &Path,
    destination: &str,
    mod_id: &str,
    version: &str,
    known: Option<(&Path, &str)>,
    owner: Option<&Owner>,
) -> Result<(PlanStatus, Option<String>, Option<String>, String), CoreError> {
    let target = game.join(paths::relative(destination)?);
    if fs::symlink_metadata(&target).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        if owner.is_none_or(|owner| owner.mode != "symlink") {
            return Ok((
                PlanStatus::Unsafe,
                owner.map(|owner| owner.mod_id.clone()),
                None,
                "An unowned or unexpected symbolic link exists at this destination.".into(),
            ));
        }
        let (_, staging) = roots(connection)?;
        let expected = staging.join(paths::relative(&owner.unwrap().staged)?);
        if fs::canonicalize(&target).ok() != fs::canonicalize(&expected).ok() {
            return Ok((
                PlanStatus::Edited,
                owner.map(|owner| owner.mod_id.clone()),
                None,
                "The managed symbolic link target was changed.".into(),
            ));
        }
    }
    let known = known.filter(|_| owner.is_some_and(|owner| hard_link_mode(&owner.mode)));
    let existing = match existing_with_known(game, destination, known) {
        Ok(value) => value,
        Err(CoreError::Deployment(message)) => {
            return Ok((PlanStatus::Unsafe, None, None, message));
        }
        Err(error) => return Err(error),
    };
    if let Some(owner) = owner {
        if owner.mod_id != mod_id {
            return Ok((
                PlanStatus::OtherMod,
                Some(owner.mod_id.clone()),
                existing,
                "Another mod owns this destination.".into(),
            ));
        }
        if existing.as_ref().is_some_and(|value| value != &owner.hash) {
            return Ok((
                PlanStatus::Edited,
                Some(owner.mod_id.clone()),
                existing,
                "The deployed file was edited.".into(),
            ));
        }
        if owner.version == version && existing.is_some() {
            return Ok((
                PlanStatus::Ready,
                Some(owner.mod_id.clone()),
                existing,
                "Already deployed and verified.".into(),
            ));
        }
        if owner.version == version && existing.is_none() {
            return Ok((
                PlanStatus::Ready,
                Some(owner.mod_id.clone()),
                None,
                "Managed file is missing; deployment will restore it.".into(),
            ));
        }
        return Ok((
            PlanStatus::Ready,
            Some(owner.mod_id.clone()),
            existing,
            "This mod owns the destination; its version can be updated.".into(),
        ));
    }
    if existing.is_some() {
        return Ok((
            PlanStatus::Unowned,
            None,
            existing,
            "An unowned file already exists.".into(),
        ));
    }
    Ok((
        PlanStatus::Ready,
        None,
        None,
        "Destination is clear.".into(),
    ))
}

fn existing(game: &Path, destination: &str) -> Result<Option<String>, CoreError> {
    existing_with_known(game, destination, None)
}

fn hard_link_mode(mode: &str) -> bool {
    matches!(mode, "hard_link" | "hard_link_only")
}

fn same_hard_link(left: &Path, right: &Path) -> bool {
    match same_file::is_same_file(left, right) {
        Ok(same) => same,
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                log::warn!(
                    "could not compare hard-link identities for {} and {}: {error}",
                    left.display(),
                    right.display()
                );
            }
            false
        }
    }
}

fn existing_with_known(
    game: &Path,
    destination: &str,
    known: Option<(&Path, &str)>,
) -> Result<Option<String>, CoreError> {
    let path = game.join(paths::relative(destination)?);
    let mut current = game.to_path_buf();
    for component in path
        .strip_prefix(game)
        .map_err(|error| deployment(error.to_string()))?
        .components()
    {
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                if current != path {
                    return Err(deployment(format!(
                        "symbolic links are not allowed in destination parents: {}",
                        current.display()
                    )));
                }
                if !current.exists() {
                    return Err(deployment(format!(
                        "symbolic link target is unavailable: {}",
                        current.display()
                    )));
                }
                if !fs::metadata(&current)?.is_file() {
                    return Err(deployment(format!(
                        "symbolic link target is not a regular file: {}",
                        current.display()
                    )));
                }
            }
            Ok(metadata) if current != path && !metadata.is_dir() => {
                return Err(deployment(format!(
                    "destination parent is not a folder: {}",
                    current.display()
                )));
            }
            Ok(metadata)
                if current == path && !metadata.is_file() && !metadata.file_type().is_symlink() =>
            {
                return Err(deployment(format!(
                    "destination is not a regular file: {}",
                    current.display()
                )));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        }
    }
    if path.exists() {
        if let Some((staged, hash)) = known
            && same_hard_link(&path, staged)
        {
            return Ok(Some(hash.into()));
        }
        hash(&path).map(Some)
    } else {
        Ok(None)
    }
}

fn create_parents(game: &Path, destination: &str) -> Result<(), CoreError> {
    let path = game.join(paths::relative(destination)?);
    let mut current = game.to_path_buf();
    for component in path
        .parent()
        .and_then(|parent| parent.strip_prefix(game).ok())
        .ok_or_else(|| deployment("invalid destination parent"))?
        .components()
    {
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err(deployment(format!(
                    "unsafe destination parent: {}",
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

fn same_volume(staging: &Path, game: &Path) -> Result<bool, CoreError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(fs::metadata(staging)?.dev() == fs::metadata(game)?.dev())
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        fn volume(path: &Path) -> Option<String> {
            match path.components().next()? {
                Component::Prefix(prefix) => match prefix.kind() {
                    Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => {
                        Some(drive.to_ascii_uppercase().to_string())
                    }
                    Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
                        Some(format!(
                            "{}\\{}",
                            server.to_string_lossy().to_lowercase(),
                            share.to_string_lossy().to_lowercase()
                        ))
                    }
                    _ => None,
                },
                _ => None,
            }
        }
        Ok(volume(staging)
            .zip(volume(game))
            .is_some_and(|(a, b)| a == b))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (staging, game);
        Ok(false)
    }
}

fn place(staged: &Path, destination: &Path, mode: &Mode) -> Result<Mode, CoreError> {
    if *mode == Mode::Symlink {
        let target = dunce::canonicalize(staged)?;
        #[cfg(unix)]
        let result = std::os::unix::fs::symlink(&target, destination);
        #[cfg(windows)]
        let result = std::os::windows::fs::symlink_file(&target, destination);
        #[cfg(not(any(unix, windows)))]
        let result: std::io::Result<()> = Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "symbolic links are unsupported on this platform",
        ));
        result.map_err(|error| deployment(format!("symbolic links unavailable: {error}; enable Developer Mode or use Auto/Copy in Settings")))?;
        return Ok(Mode::Symlink);
    }
    if matches!(mode, Mode::HardLink | Mode::HardLinkOnly) {
        match fs::hard_link(staged, destination) {
            Ok(()) => {
                return Ok(if *mode == Mode::HardLinkOnly {
                    Mode::HardLinkOnly
                } else {
                    Mode::HardLink
                });
            }
            Err(error) if *mode == Mode::HardLinkOnly => {
                return Err(deployment(format!(
                    "hard link unavailable: {error}; choose Auto or Copy in Settings"
                )));
            }
            Err(_) => {}
        }
    }
    fs::copy(staged, destination)?;
    set_readonly(destination, false)?;
    Ok(Mode::Copy)
}

fn prune_parents(game: &Path, target: &Path) -> Result<(), CoreError> {
    let mut current = target.parent();
    while let Some(path) = current {
        if path == game || !path.starts_with(game) {
            break;
        }
        let metadata = match fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                current = path.parent();
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        if metadata.file_type().is_symlink() {
            return Err(deployment(format!(
                "refusing to prune a symbolic link: {}",
                path.display()
            )));
        }
        match fs::read_dir(path) {
            Ok(mut entries) => {
                if entries.next().is_some() {
                    break;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                current = path.parent();
                continue;
            }
            Err(error) => return Err(error.into()),
        }
        match fs::remove_dir(path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        current = path.parent();
    }
    Ok(())
}

fn remove_target(path: &Path, staged: Option<&Path>) -> Result<(), CoreError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    if !metadata.file_type().is_symlink() && metadata.permissions().readonly() {
        set_readonly(path, false)?;
    }
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    if let Some(staged) = staged
        && let Err(error) = set_readonly(staged, true)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        return Err(error.into());
    }
    Ok(())
}

fn resolve_backup(
    staging: &Path,
    destination: &str,
    relative: &str,
    expected: &str,
) -> Result<PathBuf, CoreError> {
    let relative = paths::relative(relative)?;
    let recorded = staging.join(&relative);
    let mut parent = staging.to_path_buf();
    for component in relative
        .parent()
        .ok_or_else(|| deployment("invalid backup folder"))?
        .components()
    {
        parent.push(component);
        match fs::symlink_metadata(&parent) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err(deployment(format!(
                    "unsafe backup folder for {destination}"
                )));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(error) => return Err(error.into()),
        }
    }
    let verify = |path: &Path| -> Result<bool, CoreError> {
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => Ok(false),
            Ok(_) => Ok(hash(path)? == expected),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    };
    match fs::symlink_metadata(&recorded) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err(deployment(format!(
                "backup is not a regular file for {destination}"
            )));
        }
        Ok(_) if verify(&recorded)? => return Ok(recorded),
        Ok(_) => {
            return Err(deployment(format!(
                "backup changed for {destination}; restore a matching copy before retrying"
            )));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let name = Path::new(destination)
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| deployment("invalid backup filename"))?;
    let backups = staging.join("backups");
    match fs::symlink_metadata(&backups) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err(deployment("unsafe backup folder"));
        }
        Ok(_) => {
            for entry in fs::read_dir(&backups)? {
                let entry = entry?;
                if !entry.file_type()?.is_dir() {
                    continue;
                }
                for file in fs::read_dir(entry.path())? {
                    let file = file?;
                    if !file
                        .file_name()
                        .to_str()
                        .is_some_and(|value| value.eq_ignore_ascii_case(name))
                        || !verify(&file.path())?
                    {
                        continue;
                    }
                    let parent = recorded
                        .parent()
                        .ok_or_else(|| deployment("invalid backup folder"))?;
                    fs::create_dir_all(parent)?;
                    let temporary = tempfile::NamedTempFile::new_in(parent)?;
                    fs::copy(file.path(), temporary.path())?;
                    if !verify(temporary.path())? {
                        return Err(deployment(format!(
                            "backup changed while recovering {destination}"
                        )));
                    }
                    match temporary.persist_noclobber(&recorded) {
                        Ok(_) => {}
                        Err(error)
                            if error.error.kind() == std::io::ErrorKind::AlreadyExists
                                && verify(&recorded)? => {}
                        Err(error) => {
                            return Err(deployment(format!(
                                "could not restore backup for {destination}: {}",
                                error.error
                            )));
                        }
                    }
                    return Ok(recorded);
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    Err(deployment(format!(
        "backup is missing for {destination}; restore it from a catalog backup or re-import the mod before retrying"
    )))
}

fn insert_journal(connection: &Connection, journal: &Journal) -> Result<i64, CoreError> {
    connection.query_row("INSERT INTO operation_journal (profile_id, action, state, plan) VALUES ((SELECT id FROM active_profile), ?1, 'pending', ?2) RETURNING id", params![journal.action, serde_json::to_string(journal).map_err(|error| deployment(error.to_string()))?], |row| row.get(0)).map_err(CoreError::from)
}

fn update_journal(
    connection: &Connection,
    id: i64,
    index: usize,
    entry: &RecoveryEntry,
) -> Result<(), CoreError> {
    let entry = serde_json::to_string(entry).map_err(|error| deployment(error.to_string()))?;
    connection.execute("INSERT INTO journal_progress (journal_id, entry_index, entry) VALUES (?1, ?2, ?3) ON CONFLICT(journal_id, entry_index) DO UPDATE SET entry=excluded.entry", params![id, index as i64, entry])?;
    Ok(())
}

fn finish_journal(connection: &Connection, id: i64, state: &str) -> Result<(), CoreError> {
    connection.execute("UPDATE operation_journal SET state=?1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?2", params![state, id])?;
    connection.execute("DELETE FROM journal_progress WHERE journal_id=?1", [id])?;
    Ok(())
}

pub(super) fn has_pending(connection: &Connection) -> Result<bool, CoreError> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM operation_journal WHERE profile_id=(SELECT id FROM active_profile) AND state='pending')",
            [],
            |row| row.get(0),
        )
        .map_err(CoreError::from)
}

pub(super) fn recover(connection: &Connection) -> Result<(), CoreError> {
    let mut query = connection
        .prepare("SELECT id, plan FROM operation_journal WHERE profile_id=(SELECT id FROM active_profile) AND state='pending'")?;
    let rows = query
        .query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut progress = connection
        .prepare("SELECT entry_index, entry FROM journal_progress WHERE journal_id=?1")?;
    for (id, plan) in rows {
        let invalid =
            |error: serde_json::Error| deployment(format!("invalid recovery journal: {error}"));
        let mut journal: Journal = serde_json::from_str(&plan).map_err(invalid)?;
        let updates = progress
            .query_map([id], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for (index, entry) in updates {
            *journal
                .entries
                .get_mut(usize::try_from(index).unwrap_or(usize::MAX))
                .ok_or_else(|| deployment("invalid recovery journal: unknown entry"))? =
                serde_json::from_str(&entry).map_err(invalid)?;
        }
        log::warn!("recovering interrupted {} operation {id}", journal.action);
        rollback(connection, id, &journal)?;
    }
    Ok(())
}

fn rollback(connection: &Connection, id: i64, journal: &Journal) -> Result<(), CoreError> {
    let game = Path::new(&journal.game);
    let staging = Path::new(&journal.staging);
    for entry in journal.entries.iter().rev() {
        if !entry.changed {
            continue;
        }
        let target = game.join(paths::relative(&entry.destination)?);
        let current = existing(game, &entry.destination)?;
        if entry.previous_hash.is_some() || entry.backup.is_some() {
            create_parents(game, &entry.destination)?;
        }
        if journal.action == "deploy" && entry.remove {
            if current == entry.previous_hash {
                continue;
            }
            if current.as_ref().is_some_and(|hash| {
                entry
                    .backup
                    .as_ref()
                    .is_some_and(|(_, expected)| hash != expected)
            }) && current.as_ref() != Some(&entry.staged_hash)
            {
                return Err(deployment(format!(
                    "{} changed during recovery; manual resolution is required",
                    entry.destination
                )));
            }
            if target.exists() {
                remove_target(
                    &target,
                    Some(&staging.join(paths::relative(&entry.staged)?)),
                )?;
            }
            if let Some((path, expected)) = &entry.backup
                && entry.previous_hash.as_ref() == Some(expected)
            {
                let backup = resolve_backup(staging, &entry.destination, path, expected)?;
                fs::copy(&backup, &target)?;
                continue;
            }
            if entry.previous_hash.is_some() {
                fs::copy(staging.join(paths::relative(&entry.staged)?), &target)?;
                set_readonly(&target, false)?;
            }
        } else if journal.action == "deploy" {
            if current.as_ref() == Some(&entry.staged_hash) {
                remove_target(
                    &target,
                    Some(&staging.join(paths::relative(&entry.staged)?)),
                )?;
                if let Some((path, expected)) =
                    entry.rollback_backup.as_ref().or(entry.backup.as_ref())
                {
                    let backup = resolve_backup(staging, &entry.destination, path, expected)?;
                    fs::copy(&backup, &target)?;
                }
            } else if current.is_none()
                && entry
                    .rollback_backup
                    .as_ref()
                    .or(entry.backup.as_ref())
                    .is_some()
            {
                let (path, expected) = entry
                    .rollback_backup
                    .as_ref()
                    .or(entry.backup.as_ref())
                    .ok_or_else(|| deployment("missing recovery backup"))?;
                let backup = resolve_backup(staging, &entry.destination, path, expected)?;
                fs::copy(&backup, &target)?;
            } else if current != entry.previous_hash {
                return Err(deployment(format!(
                    "{} changed during recovery; manual resolution is required",
                    entry.destination
                )));
            }
        } else if journal.action == "disable" && entry.restore {
            if entry.previous_hash.is_none() {
                if let Some((_, expected)) = &entry.backup
                    && current.as_ref() == Some(expected)
                {
                    remove_target(&target, None)?;
                    prune_parents(game, &target)?;
                }
                continue;
            }
            if current.as_ref() == Some(&entry.staged_hash) {
                continue;
            }
            if current.as_ref().is_some_and(|hash| {
                hash != &entry.staged_hash
                    && entry
                        .backup
                        .as_ref()
                        .is_none_or(|(_, expected)| hash != expected)
            }) {
                return Err(deployment(format!(
                    "{} changed during recovery; manual resolution is required",
                    entry.destination
                )));
            }
            let staged = staging.join(paths::relative(&entry.staged)?);
            let source = if staged.is_file() {
                staged
            } else if let Some((path, expected)) = &entry.rollback_backup {
                resolve_backup(staging, &entry.destination, path, expected)?
            } else {
                return Err(deployment(format!(
                    "cannot restore {}: its staged file is missing; re-import the mod version or restore it from a backup before retrying",
                    entry.destination
                )));
            };
            if target.exists() {
                remove_target(&target, None)?;
            }
            fs::copy(&source, &target)?;
            set_readonly(&target, false)?;
        }
    }
    finish_journal(connection, id, "failed")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::catalog::catalog_path;
    use crate::core::import::{Destination, SourceKind, StageRequest};
    use crate::core::settings::Settings;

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

    fn stage(root: &Path, catalog: &Catalog, id: &str, version: &str, content: &[u8]) {
        stage_files(root, catalog, id, version, &[("plugins/a.asi", content)]);
    }

    #[test]
    fn explicit_mod_precedence_restores_previous_owner_on_disable() {
        let (root, catalog, _, game) = setup();
        stage(root.path(), &catalog, "a", "1", b"first");
        stage(root.path(), &catalog, "b", "1", b"second");
        apply(&catalog, "a", "1", vec![]).unwrap();
        assert!(apply(&catalog, "b", "1", vec![]).is_err());
        let plan = catalog.plan_deployment("b".into(), "1".into()).unwrap();
        let file = &plan.files[0];
        apply(
            &catalog,
            "b",
            "1",
            vec![ConflictChoice {
                destination: file.destination.clone(),
                action: Resolution::BackupReplace,
                observed_hash: file.existing_hash.clone(),
            }],
        )
        .unwrap();
        assert_eq!(fs::read(game.join("plugins/a.asi")).unwrap(), b"second");
        assert!(
            catalog
                .ownership_conflicts()
                .unwrap()
                .iter()
                .all(|conflict| conflict.resolved)
        );
        assert!(catalog.verify_deployments().unwrap()["a"].is_empty());
        assert!(catalog.verify_deployments().unwrap()["b"].is_empty());
        catalog.disable_mod("b".into(), false).unwrap();
        assert_eq!(fs::read(game.join("plugins/a.asi")).unwrap(), b"first");
        let connection = catalog.connect().unwrap();
        assert_eq!(
            owner(&connection, "plugins/a.asi").unwrap().unwrap().mod_id,
            "a"
        );
    }

    #[test]
    fn another_claimant_prevents_automatic_restore() {
        let (root, catalog, _, game) = setup();
        stage(root.path(), &catalog, "a", "1", b"first");
        stage(root.path(), &catalog, "b", "1", b"second");
        stage(root.path(), &catalog, "c", "1", b"third");
        apply(&catalog, "a", "1", vec![]).unwrap();
        let plan = catalog.plan_deployment("b".into(), "1".into()).unwrap();
        let file = &plan.files[0];
        apply(
            &catalog,
            "b",
            "1",
            vec![ConflictChoice {
                destination: file.destination.clone(),
                action: Resolution::BackupReplace,
                observed_hash: file.existing_hash.clone(),
            }],
        )
        .unwrap();
        catalog.disable_mod("b".into(), false).unwrap();
        assert!(!game.join("plugins/a.asi").exists());
        assert!(
            owner(&catalog.connect().unwrap(), "plugins/a.asi")
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn disabled_previous_owner_is_not_restored() {
        let (root, catalog, _, game) = setup();
        stage(root.path(), &catalog, "a", "1", b"first");
        stage(root.path(), &catalog, "b", "1", b"second");
        apply(&catalog, "a", "1", vec![]).unwrap();
        let plan = catalog.plan_deployment("b".into(), "1".into()).unwrap();
        let file = &plan.files[0];
        apply(
            &catalog,
            "b",
            "1",
            vec![ConflictChoice {
                destination: file.destination.clone(),
                action: Resolution::BackupReplace,
                observed_hash: file.existing_hash.clone(),
            }],
        )
        .unwrap();
        catalog.disable_mod("a".into(), false).unwrap();
        catalog.disable_mod("b".into(), false).unwrap();
        assert!(!game.join("plugins/a.asi").exists());
    }

    #[test]
    fn choosing_current_owner_suppresses_known_conflicts_without_deploying_loser() {
        let (root, catalog, _, game) = setup();
        stage(root.path(), &catalog, "a", "1", b"first");
        stage(root.path(), &catalog, "b", "1", b"second");
        apply(&catalog, "a", "1", vec![]).unwrap();
        let plan = catalog.plan_deployment("b".into(), "1".into()).unwrap();
        let file = &plan.files[0];
        apply(
            &catalog,
            "b",
            "1",
            vec![ConflictChoice {
                destination: file.destination.clone(),
                action: Resolution::Skip,
                observed_hash: file.existing_hash.clone(),
            }],
        )
        .unwrap();
        assert_eq!(fs::read(game.join("plugins/a.asi")).unwrap(), b"first");
        assert!(
            catalog
                .ownership_conflicts()
                .unwrap()
                .iter()
                .all(|conflict| conflict.resolved)
        );
        assert_eq!(
            catalog
                .plan_deployment("b".into(), "1".into())
                .unwrap()
                .files[0]
                .status,
            PlanStatus::Resolved
        );
        apply(&catalog, "b", "1", vec![]).unwrap();
        assert!(
            !catalog
                .list_mods()
                .unwrap()
                .iter()
                .find(|item| item.id == "b")
                .unwrap()
                .status
                .eq("enabled")
        );
    }

    fn stage_files(
        root: &Path,
        catalog: &Catalog,
        id: &str,
        version: &str,
        files: &[(&str, &[u8])],
    ) {
        let source = root.join(format!("{id}-{version}"));
        fs::create_dir_all(source.join("plugins")).unwrap();
        for (path, content) in files {
            fs::create_dir_all(source.join(path).parent().unwrap()).unwrap();
            fs::write(source.join(path), content).unwrap();
        }
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Folder)
            .unwrap();
        catalog
            .stage_import(StageRequest {
                token: inspection.token,
                id: id.into(),
                name: id.into(),
                version: version.into(),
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
    }

    fn apply(
        catalog: &Catalog,
        id: &str,
        version: &str,
        resolutions: Vec<ConflictChoice>,
    ) -> Result<(), CoreError> {
        catalog
            .apply_deployment(ApplyRequest {
                mod_id: id.into(),
                version: version.into(),
                resolutions,
            })
            .map(|_| ())
    }

    #[test]
    fn plans_without_writing_then_deploys_and_disables() {
        let (root, catalog, staging, game) = setup();
        stage(root.path(), &catalog, "sample", "1", b"mod");
        let plan = catalog
            .plan_deployment("sample".into(), "1".into())
            .unwrap();
        assert_eq!(plan.files[0].status, PlanStatus::Ready);
        assert!(!game.join("plugins/a.asi").exists());
        apply(&catalog, "sample", "1", vec![]).unwrap();
        assert_eq!(fs::read(game.join("plugins/a.asi")).unwrap(), b"mod");
        assert_eq!(catalog.list_mods().unwrap()[0].status, "enabled");
        assert!(staging.join("sample/1/payload/plugins/a.asi").exists());
        catalog.disable_mod("sample".into(), false).unwrap();
        assert!(!game.join("plugins/a.asi").exists());
        assert!(!game.join("plugins").exists());
        assert_eq!(catalog.list_mods().unwrap()[0].status, "disabled");
    }

    #[test]
    fn recognizes_hard_links_without_treating_equal_copies_as_the_same_file() {
        let (root, catalog, staging, game) = setup();
        stage(root.path(), &catalog, "sample", "1", b"mod");
        let staged = staging.join("sample/1/payload/plugins/a.asi");
        let copy = root.path().join("copy.asi");
        fs::copy(&staged, &copy).unwrap();
        assert!(!same_hard_link(&staged, &copy));
        fs::hard_link(&staged, game.join("linked.asi")).unwrap();
        assert!(same_hard_link(&staged, &game.join("linked.asi")));
        assert!(!same_hard_link(&staged, &game.join("missing.asi")));
        apply(&catalog, "sample", "1", vec![]).unwrap();
        let destination = game.join("plugins/a.asi");
        assert!(same_hard_link(&staged, &destination));
        assert!(catalog.verify_deployments().unwrap()["sample"].is_empty());
        super::super::files::set_readonly(&destination, false).unwrap();
        fs::write(&destination, b"edited").unwrap();
        assert!(catalog.verify_deployments().unwrap()["sample"][0].contains("edited"));
    }

    #[test]
    fn disables_an_undeployed_mod_without_requiring_a_game_folder() {
        let (root, catalog, _, _) = setup();
        stage(root.path(), &catalog, "sample", "1", b"mod");
        catalog
            .save_settings(super::super::settings::Settings {
                staging_path: catalog.settings().unwrap().staging_path,
                game_path: None,
            })
            .unwrap();
        catalog.disable_mod("sample".into(), false).unwrap();
        assert_eq!(catalog.list_mods().unwrap()[0].status, "disabled");
        assert!(
            catalog
                .history(Some("sample".into()))
                .unwrap()
                .iter()
                .any(|item| item.action == "mod_disabled")
        );
    }

    #[test]
    fn edited_files_can_be_kept_or_discarded_and_unchanged_files_are_marked() {
        let (root, catalog, _, game) = setup();
        stage(root.path(), &catalog, "sample", "1", b"original");
        catalog.set_strategy("copy".into()).unwrap();
        let initial = catalog
            .plan_deployment("sample".into(), "1".into())
            .unwrap();
        assert!(initial.files[0].changed);
        apply(&catalog, "sample", "1", vec![]).unwrap();
        assert!(
            !catalog
                .plan_deployment("sample".into(), "1".into())
                .unwrap()
                .files[0]
                .changed
        );
        fs::write(game.join("plugins/a.asi"), b"edited").unwrap();
        let plan = catalog
            .plan_deployment("sample".into(), "1".into())
            .unwrap();
        assert!(plan.files[0].changed);
        let keep = ConflictChoice {
            destination: "plugins/a.asi".into(),
            action: Resolution::Keep,
            observed_hash: plan.files[0].existing_hash.clone(),
        };
        assert_eq!(
            catalog
                .apply_deployment(ApplyRequest {
                    mod_id: "sample".into(),
                    version: "1".into(),
                    resolutions: vec![keep]
                })
                .unwrap()
                .copies,
            0
        );
        assert_eq!(fs::read(game.join("plugins/a.asi")).unwrap(), b"edited");
        let discard = ConflictChoice {
            destination: "plugins/a.asi".into(),
            action: Resolution::BackupReplace,
            observed_hash: plan.files[0].existing_hash.clone(),
        };
        assert_eq!(
            catalog
                .apply_deployment(ApplyRequest {
                    mod_id: "sample".into(),
                    version: "1".into(),
                    resolutions: vec![discard]
                })
                .unwrap()
                .copies,
            1
        );
        assert_eq!(fs::read(game.join("plugins/a.asi")).unwrap(), b"original");
    }

    #[test]
    fn verifies_deployed_files_and_reports_missing_edited_and_unowned_files() {
        let (root, catalog, _, game) = setup();
        stage(root.path(), &catalog, "sample", "1", b"mod");
        assert!(catalog.verify_deployments().unwrap().is_empty());
        apply(&catalog, "sample", "1", vec![]).unwrap();
        assert!(catalog.verify_deployments().unwrap()["sample"].is_empty());
        fs::remove_file(game.join("plugins/a.asi")).unwrap();
        assert!(
            catalog.verify_deployments().unwrap()["sample"][0].contains("managed file is missing")
        );
        fs::write(game.join("plugins/a.asi"), b"edited").unwrap();
        assert!(catalog.verify_deployments().unwrap()["sample"][0].contains("edited"));
        let connection = catalog.connect().unwrap();
        connection
            .execute("DELETE FROM file_ownership", [])
            .unwrap();
        drop(connection);
        assert!(
            catalog.verify_deployments().unwrap()["sample"][0].contains("no managed ownership")
        );
        fs::remove_file(game.join("plugins/a.asi")).unwrap();
        assert!(
            catalog.verify_deployments().unwrap()["sample"][0].contains("no managed ownership")
        );
    }

    #[test]
    fn verification_ignores_unowned_preserved_configuration() {
        let (root, catalog, _, game) = setup();
        stage_files(
            root.path(),
            &catalog,
            "sample",
            "1",
            &[("plugins/a.asi", b"mod"), ("plugins/a.ini", b"default")],
        );
        fs::create_dir(game.join("plugins")).unwrap();
        fs::write(game.join("plugins/a.ini"), b"user config").unwrap();
        apply(&catalog, "sample", "1", vec![]).unwrap();
        assert!(catalog.verify_deployments().unwrap()["sample"].is_empty());
        assert_eq!(
            fs::read(game.join("plugins/a.ini")).unwrap(),
            b"user config"
        );
    }

    #[test]
    fn symbolic_links_are_opt_in_and_report_filesystem_support() {
        let (root, catalog, staging, game) = setup();
        stage(root.path(), &catalog, "sample", "1", b"mod");
        assert_eq!(catalog.strategy().unwrap(), "auto");
        catalog.set_strategy("symlink".into()).unwrap();
        let plan = catalog
            .plan_deployment("sample".into(), "1".into())
            .unwrap();
        assert_eq!(plan.files[0].mode, Mode::Symlink);
        let result = catalog.apply_deployment(ApplyRequest {
            mod_id: "sample".into(),
            version: "1".into(),
            resolutions: vec![],
        });
        match result {
            Ok(result) => {
                assert_eq!(result.symlinks, 1);
                assert!(
                    fs::symlink_metadata(game.join("plugins/a.asi"))
                        .unwrap()
                        .file_type()
                        .is_symlink()
                );
                assert_eq!(fs::read(game.join("plugins/a.asi")).unwrap(), b"mod");
                assert!(
                    catalog
                        .plan_deployment("sample".into(), "1".into())
                        .unwrap()
                        .files[0]
                        .status
                        == PlanStatus::Ready
                );
                catalog.disable_mod("sample".into(), false).unwrap();
                assert!(!game.join("plugins/a.asi").exists());
                assert!(staging.join("sample/1/payload/plugins/a.asi").exists());
            }

            Err(error) => {
                #[cfg(windows)]
                assert!(error.to_string().contains("symbolic links unavailable"));
                #[cfg(not(windows))]
                panic!("symbolic link deployment failed: {error}");
            }
        }
    }

    #[test]
    fn missing_staged_files_report_the_mod_and_version() {
        let (root, catalog, staging, _) = setup();
        stage(root.path(), &catalog, "sample", "1", b"mod");
        let file = staging.join("sample/1/payload/plugins/a.asi");
        set_readonly(&file, false).unwrap();
        fs::remove_file(file).unwrap();
        let error = catalog
            .plan_deployment("sample".into(), "1".into())
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("staged file missing for sample 1")
        );
    }

    #[test]
    fn dependency_warnings_do_not_block_deployment() {
        let (root, catalog, _, game) = setup();
        stage(root.path(), &catalog, "sample", "1", b"mod");
        catalog
            .set_dependencies(
                "sample".into(),
                "1".into(),
                vec![crate::core::dependencies::Dependency {
                    id: "missing".into(),
                    range: Some(">=1.0.0".into()),
                    optional: false,
                }],
            )
            .unwrap();
        let plan = catalog
            .plan_deployment("sample".into(), "1".into())
            .unwrap();
        assert!(plan.warnings.iter().any(|warning| warning.id == "missing"));
        apply(&catalog, "sample", "1", vec![]).unwrap();
        assert!(game.join("plugins/a.asi").exists());
    }

    #[test]
    fn preserves_existing_configuration_and_honors_copy_strategy() {
        let (root, catalog, _, game) = setup();
        stage_files(
            root.path(),
            &catalog,
            "sample",
            "1",
            &[("plugins/a.asi", b"mod"), ("plugins/a.ini", b"default")],
        );
        fs::create_dir(game.join("plugins")).unwrap();
        fs::write(game.join("plugins/a.ini"), b"user config").unwrap();
        catalog.set_strategy("copy".into()).unwrap();
        let plan = catalog
            .plan_deployment("sample".into(), "1".into())
            .unwrap();
        assert!(
            plan.files
                .iter()
                .find(|file| file.destination == "plugins/a.ini")
                .unwrap()
                .status
                == PlanStatus::Preserved
        );
        assert!(
            plan.files
                .iter()
                .find(|file| file.destination == "plugins/a.asi")
                .unwrap()
                .mode
                == Mode::Copy
        );
        let result = catalog
            .apply_deployment(ApplyRequest {
                mod_id: "sample".into(),
                version: "1".into(),
                resolutions: vec![],
            })
            .unwrap();
        assert_eq!(result.copies, 1);
        assert_eq!(
            fs::read(game.join("plugins/a.ini")).unwrap(),
            b"user config"
        );
    }

    #[test]
    fn configurations_are_independent_copies_that_outlive_the_mod() {
        for strategy in ["auto", "hard_link"] {
            let (root, catalog, staging, game) = setup();
            let files: &[(&str, &[u8])] =
                &[("plugins/a.asi", b"mod"), ("plugins/a.ini", b"default")];
            stage_files(root.path(), &catalog, "sample", "1", files);
            stage_files(root.path(), &catalog, "sample", "2", files);
            catalog.set_strategy(strategy.into()).unwrap();
            apply(&catalog, "sample", "1", vec![]).unwrap();
            let config = game.join("plugins/a.ini");
            fs::write(&config, b"user settings").unwrap();
            assert_eq!(
                fs::read(staging.join("sample/1/payload/plugins/a.ini")).unwrap(),
                b"default"
            );
            assert!(catalog.verify_deployments().unwrap()["sample"].is_empty());
            apply(&catalog, "sample", "2", vec![]).unwrap();
            catalog.disable_mod("sample".into(), false).unwrap();
            assert!(!game.join("plugins/a.asi").exists());
            assert_eq!(fs::read(&config).unwrap(), b"user settings");
            apply(&catalog, "sample", "2", vec![]).unwrap();
            catalog.remove_mod("sample".into(), true, false).unwrap();
            assert_eq!(fs::read(&config).unwrap(), b"user settings");
        }
    }

    #[test]
    fn a_missing_configuration_is_not_an_issue_and_is_deployed_again() {
        let (root, catalog, staging, game) = setup();
        stage_files(
            root.path(),
            &catalog,
            "sample",
            "1",
            &[("plugins/a.asi", b"mod"), ("plugins/a.ini", b"default")],
        );
        apply(&catalog, "sample", "1", vec![]).unwrap();
        let config = game.join("plugins/a.ini");
        fs::remove_file(&config).unwrap();
        assert!(catalog.verify_deployments().unwrap()["sample"].is_empty());
        let staged = staging.join("sample/1/payload/plugins/a.ini");
        set_readonly(&staged, false).unwrap();
        fs::write(&staged, b"settings saved through an old link").unwrap();
        apply(&catalog, "sample", "1", vec![]).unwrap();
        assert_eq!(
            fs::read(&config).unwrap(),
            b"settings saved through an old link"
        );
        fs::write(&config, b"still writable").unwrap();
    }

    #[test]
    fn a_mod_with_only_existing_configurations_can_be_toggled() {
        let (root, catalog, _, game) = setup();
        stage_files(
            root.path(),
            &catalog,
            "sample",
            "1",
            &[("plugins/a.ini", b"default")],
        );
        for _ in 0..2 {
            apply(&catalog, "sample", "1", vec![]).unwrap();
            assert_eq!(catalog.list_mods().unwrap()[0].status, "enabled");
            catalog.disable_mod("sample".into(), false).unwrap();
            assert_eq!(catalog.list_mods().unwrap()[0].status, "disabled");
            assert!(game.join("plugins/a.ini").is_file());
        }
        assert!(catalog.disable_mod("sample".into(), false).is_err());
    }

    #[test]
    fn auto_and_manual_configurations_are_writable_preserved_and_not_owned() {
        let (root, catalog, staging, game) = setup();
        stage_files(
            root.path(),
            &catalog,
            "sample",
            "1",
            &[
                ("plugins/rv_config.txt", b"default"),
                ("plugins/data.bin", b"data"),
                ("plugins/managed.ini", b"managed"),
            ],
        );
        let connection = catalog.connect().unwrap();
        connection
            .execute(
                "UPDATE version_files SET config_override=1 WHERE relative_path='plugins/data.bin'",
                [],
            )
            .unwrap();
        connection.execute("UPDATE version_files SET config_override=0 WHERE relative_path='plugins/managed.ini'", []).unwrap();
        assert_eq!(
            catalog
                .import_decisions("sample".into(), vec!["plugins/data.bin".into()])
                .unwrap()["plugins/data.bin"]
                .config_override,
            Some(true)
        );
        apply(&catalog, "sample", "1", vec![]).unwrap();
        let owned: i64 = connection.query_row("SELECT COUNT(*) FROM file_ownership WHERE destination IN ('plugins/rv_config.txt','plugins/data.bin')", [], |row| row.get(0)).unwrap();
        assert_eq!(owned, 0);
        fs::write(game.join("plugins/rv_config.txt"), b"rv settings").unwrap();
        fs::write(game.join("plugins/data.bin"), b"user data").unwrap();
        assert!(catalog.verify_deployments().unwrap()["sample"].is_empty());
        catalog.disable_mod("sample".into(), false).unwrap();
        assert_eq!(
            fs::read(game.join("plugins/rv_config.txt")).unwrap(),
            b"rv settings"
        );
        assert_eq!(
            fs::read(game.join("plugins/data.bin")).unwrap(),
            b"user data"
        );
        assert!(!game.join("plugins/managed.ini").exists());
        assert!(
            staging
                .join("sample/1/payload/plugins/rv_config.txt")
                .exists()
        );
    }

    #[test]
    fn linked_configurations_from_earlier_versions_are_released() {
        let (root, catalog, staging, game) = setup();
        for id in ["sample", "other"] {
            let (native, config) = (format!("plugins/{id}.asi"), format!("plugins/{id}.ini"));
            stage_files(
                root.path(),
                &catalog,
                id,
                "1",
                &[(&native, b"mod"), (&config, b"settings")],
            );
            apply(&catalog, id, "1", vec![]).unwrap();
        }
        let config = game.join("plugins/other.ini");
        let staged = staging.join("other/1/payload/plugins/other.ini");
        fs::remove_file(&config).unwrap();
        fs::hard_link(&staged, &config).unwrap();
        catalog.connect().unwrap().execute("INSERT INTO file_ownership (profile_id, version_file_id, destination, staged_sha256, deployment_mode) SELECT 1, id, destination, sha256, 'hard_link' FROM version_files WHERE destination='plugins/other.ini'", []).unwrap();
        assert!(fs::write(&config, b"blocked").is_err());

        catalog.disable_mod("sample".into(), false).unwrap();
        fs::write(&config, b"changed").unwrap();
        assert_eq!(fs::read(&staged).unwrap(), b"settings");
        assert!(fs::metadata(&staged).unwrap().permissions().readonly());
        catalog.disable_mod("other".into(), false).unwrap();
        assert_eq!(fs::read(&config).unwrap(), b"changed");
        assert_eq!(fs::read_dir(game.join("plugins")).unwrap().count(), 2);
    }

    #[test]
    fn exclusions_skip_new_files_and_require_review_for_deployed_files() {
        let (root, catalog, _, game) = setup();
        stage(root.path(), &catalog, "sample", "1", b"mod");
        catalog
            .set_exclusions(None, vec!["plugins/*.asi".into()])
            .unwrap();
        let plan = catalog
            .plan_deployment("sample".into(), "1".into())
            .unwrap();
        assert!(plan.files[0].excluded);
        assert!(!plan.files[0].remove);
        assert!(apply(&catalog, "sample", "1", vec![]).is_err());
        assert!(!game.join("plugins/a.asi").exists());
        catalog.set_exclusions(None, vec![]).unwrap();
        apply(&catalog, "sample", "1", vec![]).unwrap();
        catalog
            .set_exclusions(Some("sample".into()), vec!["plugins/*.asi".into()])
            .unwrap();
        let plan = catalog
            .plan_deployment("sample".into(), "1".into())
            .unwrap();
        assert!(plan.files[0].remove);
        assert!(apply(&catalog, "sample", "1", vec![]).is_err());
        apply(
            &catalog,
            "sample",
            "1",
            vec![ConflictChoice {
                destination: "plugins/a.asi".into(),
                action: Resolution::RemoveExcluded,
                observed_hash: plan.files[0].existing_hash.clone(),
            }],
        )
        .unwrap();
        assert!(!game.join("plugins/a.asi").exists());
        assert_eq!(catalog.list_mods().unwrap()[0].status, "disabled");
    }

    #[test]
    fn stops_for_unowned_files_and_restores_explicit_backups() {
        let (root, catalog, staging, game) = setup();
        stage(root.path(), &catalog, "sample", "1", b"mod");
        fs::create_dir(game.join("plugins")).unwrap();
        fs::write(game.join("plugins/a.asi"), b"original").unwrap();
        let plan = catalog
            .plan_deployment("sample".into(), "1".into())
            .unwrap();
        assert_eq!(plan.files[0].status, PlanStatus::Unowned);
        assert!(apply(&catalog, "sample", "1", vec![]).is_err());
        assert_eq!(fs::read(game.join("plugins/a.asi")).unwrap(), b"original");
        let choice = ConflictChoice {
            destination: "plugins/a.asi".into(),
            action: Resolution::BackupReplace,
            observed_hash: plan.files[0].existing_hash.clone(),
        };
        apply(&catalog, "sample", "1", vec![choice]).unwrap();
        assert_eq!(fs::read(game.join("plugins/a.asi")).unwrap(), b"mod");
        assert!(staging.join("backups").exists());
        catalog.disable_mod("sample".into(), false).unwrap();
        assert_eq!(fs::read(game.join("plugins/a.asi")).unwrap(), b"original");
    }

    #[test]
    fn stops_for_edited_managed_files_and_can_keep_edits() {
        let (root, catalog, _, game) = setup();
        stage(root.path(), &catalog, "sample", "1", b"mod");
        apply(&catalog, "sample", "1", vec![]).unwrap();
        remove_target(
            &game.join("plugins/a.asi"),
            Some(&root.path().join("staging/sample/1/payload/plugins/a.asi")),
        )
        .unwrap();
        fs::write(game.join("plugins/a.asi"), b"edited").unwrap();
        let plan = catalog
            .plan_deployment("sample".into(), "1".into())
            .unwrap();
        assert_eq!(plan.files[0].status, PlanStatus::Edited);
        assert!(catalog.disable_mod("sample".into(), false).is_err());
        catalog.disable_mod("sample".into(), true).unwrap();
        assert_eq!(fs::read(game.join("plugins/a.asi")).unwrap(), b"edited");
    }

    #[test]
    fn pending_journal_recovers_a_crash_without_touching_unrelated_files() {
        let (root, catalog, staging, game) = setup();
        stage(root.path(), &catalog, "sample", "1", b"mod");
        fs::create_dir(game.join("plugins")).unwrap();
        fs::copy(
            staging.join("sample/1/payload/plugins/a.asi"),
            game.join("plugins/a.asi"),
        )
        .unwrap();
        fs::write(game.join("unrelated.txt"), b"keep").unwrap();
        let connection = catalog.connect().unwrap();
        let journal = Journal {
            action: "deploy".into(),
            game: game.to_str().unwrap().into(),
            staging: staging.to_str().unwrap().into(),
            entries: vec![RecoveryEntry {
                destination: "plugins/a.asi".into(),
                staged: "sample/1/payload/plugins/a.asi".into(),
                staged_hash: hash(&staging.join("sample/1/payload/plugins/a.asi")).unwrap(),
                previous_hash: None,
                backup: None,
                rollback_backup: None,
                mode: Some(Mode::Copy),
                restore: false,
                changed: true,
                remove: false,
            }],
        };
        insert_journal(&connection, &journal).unwrap();
        drop(connection);
        catalog.connect().unwrap();
        assert!(!game.join("plugins/a.asi").exists());
        assert_eq!(fs::read(game.join("unrelated.txt")).unwrap(), b"keep");
    }

    #[test]
    fn recovery_applies_progress_recorded_after_the_journal_was_created() {
        let (root, catalog, staging, game) = setup();
        stage(root.path(), &catalog, "sample", "1", b"mod");
        let connection = catalog.connect().unwrap();
        let mut journal = Journal {
            action: "deploy".into(),
            game: game.to_str().unwrap().into(),
            staging: staging.to_str().unwrap().into(),
            entries: vec![RecoveryEntry {
                destination: "plugins/a.asi".into(),
                staged: "sample/1/payload/plugins/a.asi".into(),
                staged_hash: hash(&staging.join("sample/1/payload/plugins/a.asi")).unwrap(),
                previous_hash: None,
                backup: None,
                rollback_backup: None,
                mode: None,
                restore: false,
                changed: false,
                remove: false,
            }],
        };
        let id = insert_journal(&connection, &journal).unwrap();
        journal.entries[0].changed = true;
        update_journal(&connection, id, 0, &journal.entries[0]).unwrap();
        fs::create_dir(game.join("plugins")).unwrap();
        fs::write(game.join("plugins/a.asi"), b"mod").unwrap();
        drop(connection);

        let connection = catalog.connect().unwrap();
        assert!(!game.join("plugins/a.asi").exists());
        let remaining: i64 = connection
            .query_row("SELECT COUNT(*) FROM journal_progress", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(remaining, 0);
        assert!(!has_pending(&connection).unwrap());
    }

    #[test]
    fn rollback_removes_newer_only_files_and_records_history() {
        let (root, catalog, _, game) = setup();
        stage(root.path(), &catalog, "sample", "1", b"old");
        stage_files(
            root.path(),
            &catalog,
            "sample",
            "2",
            &[("plugins/a.asi", b"new"), ("plugins/extra.asi", b"extra")],
        );
        apply(&catalog, "sample", "2", vec![]).unwrap();
        assert!(game.join("plugins/extra.asi").exists());
        let plan = catalog
            .plan_deployment("sample".into(), "1".into())
            .unwrap();
        assert!(
            plan.files
                .iter()
                .any(|file| file.destination == "plugins/extra.asi" && file.remove)
        );
        apply(&catalog, "sample", "1", vec![]).unwrap();
        assert_eq!(fs::read(game.join("plugins/a.asi")).unwrap(), b"old");
        assert!(!game.join("plugins/extra.asi").exists());
        assert_eq!(catalog.list_mods().unwrap()[0].version, "1");
        assert_eq!(
            catalog
                .versions("sample".into())
                .unwrap()
                .iter()
                .find(|version| version.version == "1")
                .unwrap()
                .status,
            "enabled"
        );
        assert_eq!(
            catalog
                .versions("sample".into())
                .unwrap()
                .iter()
                .find(|version| version.version == "2")
                .unwrap()
                .status,
            "disabled"
        );
        assert!(
            catalog
                .history(Some("sample".into()))
                .unwrap()
                .iter()
                .any(|item| item.action == "mod_rolled_back")
        );
        assert_eq!(catalog.dashboard().unwrap().enabled, 1);
    }

    #[test]
    fn concurrent_reads_do_not_roll_back_a_running_deployment() {
        let (root, catalog, _, game) = setup();
        let names = (0..40)
            .map(|index| format!("plugins/file-{index}.asi"))
            .collect::<Vec<_>>();
        let files = names
            .iter()
            .map(|name| (name.as_str(), name.as_bytes()))
            .collect::<Vec<_>>();
        stage_files(root.path(), &catalog, "sample", "1", &files);
        let done = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = catalog.settings();
                }
            });
            let result = apply(&catalog, "sample", "1", vec![]);
            done.store(true, std::sync::atomic::Ordering::Relaxed);
            result.unwrap();
        });
        for name in &names {
            assert!(game.join(name).is_file(), "{name} was rolled back");
        }
        let state: String = catalog
            .connect()
            .unwrap()
            .query_row("SELECT state FROM operation_journal", [], |row| row.get(0))
            .unwrap();
        assert_eq!(state, "completed");
    }

    #[test]
    fn failed_disable_restores_files_whose_folders_were_pruned() {
        let (root, catalog, staging, game) = setup();
        fs::write(game.join("z.dll"), b"original").unwrap();
        let source = root.path().join("source");
        fs::create_dir_all(source.join("plugins/nested")).unwrap();
        fs::write(source.join("plugins/nested/a.asi"), b"mod").unwrap();
        fs::write(source.join("z.dll"), b"replacement").unwrap();
        let inspection = catalog
            .inspect_import(source.to_str().unwrap().into(), SourceKind::Folder)
            .unwrap();
        catalog
            .stage_import(StageRequest {
                token: inspection.token,
                id: "sample".into(),
                name: "sample".into(),
                version: "1".into(),
                dependencies: vec![],
                exclusions: None,
                source_url: None,
                destinations: inspection
                    .files
                    .iter()
                    .map(|file| Destination {
                        path: file.path.clone(),
                        destination: Some(file.path.clone()),
                        exclude: false,
                        config_override: None,
                    })
                    .collect(),
            })
            .unwrap();
        let plan = catalog
            .plan_deployment("sample".into(), "1".into())
            .unwrap();
        let conflict = plan
            .files
            .iter()
            .find(|file| file.destination == "z.dll")
            .unwrap();
        apply(
            &catalog,
            "sample",
            "1",
            vec![ConflictChoice {
                destination: "z.dll".into(),
                action: Resolution::BackupReplace,
                observed_hash: conflict.existing_hash.clone(),
            }],
        )
        .unwrap();
        let backup: String = catalog
            .connect()
            .unwrap()
            .query_row("SELECT backup_path FROM backups", [], |row| row.get(0))
            .unwrap();
        fs::write(staging.join(backup), b"tampered").unwrap();

        let error = catalog
            .disable_mod("sample".into(), false)
            .unwrap_err()
            .to_string();
        assert!(!error.contains("recovery also failed"), "{error}");
        assert_eq!(fs::read(game.join("plugins/nested/a.asi")).unwrap(), b"mod");
        assert_eq!(fs::read(game.join("z.dll")).unwrap(), b"replacement");
        catalog.settings().unwrap();
    }

    #[test]
    fn disable_recovery_does_not_recreate_files_missing_before_the_operation() {
        let (root, catalog, staging, game) = setup();
        fs::create_dir(game.join("scripts")).unwrap();
        fs::write(game.join("scripts/z.luau"), b"original").unwrap();
        stage_files(
            root.path(),
            &catalog,
            "sample",
            "1",
            &[
                ("plugins/a.asi", b"mod"),
                ("scripts/z.luau", b"replacement"),
            ],
        );
        let plan = catalog
            .plan_deployment("sample".into(), "1".into())
            .unwrap();
        let conflict = plan
            .files
            .iter()
            .find(|file| file.destination == "scripts/z.luau")
            .unwrap();
        apply(
            &catalog,
            "sample",
            "1",
            vec![ConflictChoice {
                destination: "scripts/z.luau".into(),
                action: Resolution::BackupReplace,
                observed_hash: conflict.existing_hash.clone(),
            }],
        )
        .unwrap();
        let backup: String = catalog
            .connect()
            .unwrap()
            .query_row("SELECT backup_path FROM backups", [], |row| row.get(0))
            .unwrap();
        fs::remove_file(game.join("plugins/a.asi")).unwrap();
        fs::remove_dir(game.join("plugins")).unwrap();
        fs::remove_file(staging.join(backup)).unwrap();
        let error = catalog
            .disable_mod("sample".into(), false)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("backup is missing for scripts/z.luau"),
            "{error}"
        );
        assert!(!error.contains("recovery also failed"), "{error}");
        assert!(!game.join("plugins").exists());
        assert_eq!(
            fs::read(game.join("scripts/z.luau")).unwrap(),
            b"replacement"
        );
        assert_eq!(catalog.list_mods().unwrap()[0].status, "enabled");
        assert_eq!(
            catalog
                .connect()
                .unwrap()
                .query_row(
                    "SELECT COUNT(*) FROM operation_journal WHERE action='disable'",
                    [],
                    |row| row.get::<_, i64>(0)
                )
                .unwrap(),
            0
        );

        let connection = catalog.connect().unwrap();
        let journal = Journal {
            action: "disable".into(),
            game: game.to_string_lossy().into_owned(),
            staging: staging.to_string_lossy().into_owned(),
            entries: vec![RecoveryEntry {
                destination: "plugins/a.asi".into(),
                staged: "sample/1/payload/plugins/a.asi".into(),
                staged_hash: "managed".into(),
                previous_hash: None,
                backup: None,
                rollback_backup: None,
                mode: None,
                restore: true,
                changed: true,
                remove: false,
            }],
        };
        let id = insert_journal(&connection, &journal).unwrap();
        recover(&connection).unwrap();
        assert_eq!(
            connection
                .query_row(
                    "SELECT state FROM operation_journal WHERE id=?1",
                    [id],
                    |row| row.get::<_, String>(0)
                )
                .unwrap(),
            "failed"
        );
        assert!(!game.join("plugins").exists());
    }

    #[test]
    fn disable_restores_a_missing_recorded_backup_from_a_verified_duplicate() {
        let (root, catalog, staging, game) = setup();
        fs::create_dir(game.join("plugins")).unwrap();
        fs::write(game.join("plugins/z.asi"), b"original").unwrap();
        stage_files(
            root.path(),
            &catalog,
            "sample",
            "1",
            &[("plugins/z.asi", b"replacement")],
        );
        let plan = catalog
            .plan_deployment("sample".into(), "1".into())
            .unwrap();
        let conflict = plan
            .files
            .iter()
            .find(|file| file.destination == "plugins/z.asi")
            .unwrap();
        apply(
            &catalog,
            "sample",
            "1",
            vec![ConflictChoice {
                destination: "plugins/z.asi".into(),
                action: Resolution::BackupReplace,
                observed_hash: conflict.existing_hash.clone(),
            }],
        )
        .unwrap();
        let backup: String = catalog
            .connect()
            .unwrap()
            .query_row("SELECT backup_path FROM backups", [], |row| row.get(0))
            .unwrap();
        let duplicate = staging.join("backups/another-copy/z.asi");
        fs::create_dir_all(duplicate.parent().unwrap()).unwrap();
        fs::copy(staging.join(&backup), &duplicate).unwrap();
        fs::remove_file(staging.join(&backup)).unwrap();
        catalog.disable_mod("sample".into(), false).unwrap();
        assert_eq!(fs::read(game.join("plugins/z.asi")).unwrap(), b"original");
        assert_eq!(fs::read(staging.join(&backup)).unwrap(), b"original");
        assert_eq!(fs::read(duplicate).unwrap(), b"original");
        assert_eq!(catalog.list_mods().unwrap()[0].status, "disabled");
        assert!(!super::has_pending(&catalog.connect().unwrap()).unwrap());
    }

    #[test]
    fn keeping_edits_does_not_require_a_missing_original_backup() {
        let (root, catalog, staging, game) = setup();
        catalog.set_strategy("copy".into()).unwrap();
        fs::create_dir(game.join("plugins")).unwrap();
        fs::write(game.join("plugins/z.asi"), b"original").unwrap();
        stage_files(
            root.path(),
            &catalog,
            "sample",
            "1",
            &[("plugins/z.asi", b"replacement")],
        );
        let plan = catalog
            .plan_deployment("sample".into(), "1".into())
            .unwrap();
        let conflict = plan
            .files
            .iter()
            .find(|file| file.destination == "plugins/z.asi")
            .unwrap();
        apply(
            &catalog,
            "sample",
            "1",
            vec![ConflictChoice {
                destination: "plugins/z.asi".into(),
                action: Resolution::BackupReplace,
                observed_hash: conflict.existing_hash.clone(),
            }],
        )
        .unwrap();
        let backup: String = catalog
            .connect()
            .unwrap()
            .query_row("SELECT backup_path FROM backups", [], |row| row.get(0))
            .unwrap();
        fs::remove_file(staging.join(backup)).unwrap();
        fs::write(game.join("plugins/z.asi"), b"edited").unwrap();
        catalog.disable_mod("sample".into(), true).unwrap();
        assert_eq!(fs::read(game.join("plugins/z.asi")).unwrap(), b"edited");
        assert_eq!(catalog.list_mods().unwrap()[0].status, "disabled");
    }

    #[test]
    fn disable_can_remove_a_deployed_file_with_missing_staging_and_still_roll_back() {
        let (root, catalog, staging, game) = setup();
        stage(root.path(), &catalog, "sample", "1", b"mod");
        apply(&catalog, "sample", "1", vec![]).unwrap();
        let staged = staging.join("sample/1/payload/plugins/a.asi");
        set_readonly(&staged, false).unwrap();
        fs::remove_file(&staged).unwrap();
        catalog.disable_mod("sample".into(), false).unwrap();
        assert!(!game.join("plugins/a.asi").exists());
        assert_eq!(catalog.list_mods().unwrap()[0].status, "disabled");
        assert!(
            !staging.join("backups").exists()
                || fs::read_dir(staging.join("backups"))
                    .unwrap()
                    .next()
                    .is_none()
        );

        let (root, catalog, staging, game) = setup();
        fs::create_dir(game.join("plugins")).unwrap();
        fs::write(game.join("plugins/z.asi"), b"original").unwrap();
        stage_files(
            root.path(),
            &catalog,
            "sample",
            "1",
            &[("plugins/a.asi", b"mod"), ("plugins/z.asi", b"replacement")],
        );
        let plan = catalog
            .plan_deployment("sample".into(), "1".into())
            .unwrap();
        let conflict = plan
            .files
            .iter()
            .find(|file| file.destination == "plugins/z.asi")
            .unwrap();
        apply(
            &catalog,
            "sample",
            "1",
            vec![ConflictChoice {
                destination: "plugins/z.asi".into(),
                action: Resolution::BackupReplace,
                observed_hash: conflict.existing_hash.clone(),
            }],
        )
        .unwrap();
        let backup: String = catalog
            .connect()
            .unwrap()
            .query_row("SELECT backup_path FROM backups", [], |row| row.get(0))
            .unwrap();
        let staged = staging.join("sample/1/payload/plugins/a.asi");
        set_readonly(&staged, false).unwrap();
        fs::remove_file(staged).unwrap();
        fs::remove_file(staging.join(backup)).unwrap();
        let error = catalog
            .disable_mod("sample".into(), false)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("backup is missing for plugins/z.asi"),
            "{error}"
        );
        assert!(!error.contains("recovery also failed"), "{error}");
        assert_eq!(fs::read(game.join("plugins/a.asi")).unwrap(), b"mod");
        assert_eq!(
            fs::read(game.join("plugins/z.asi")).unwrap(),
            b"replacement"
        );
    }

    #[test]
    fn removing_an_excluded_file_keeps_a_mod_with_kept_edits_enabled() {
        let (root, catalog, _, game) = setup();
        stage_files(
            root.path(),
            &catalog,
            "sample",
            "1",
            &[("plugins/a.asi", b"a"), ("plugins/b.asi", b"b")],
        );
        apply(&catalog, "sample", "1", vec![]).unwrap();
        fs::remove_file(game.join("plugins/a.asi")).unwrap();
        fs::write(game.join("plugins/a.asi"), b"edited").unwrap();
        catalog
            .set_exclusions(Some("sample".into()), vec!["plugins/b.asi".into()])
            .unwrap();
        let plan = catalog
            .plan_deployment("sample".into(), "1".into())
            .unwrap();
        let resolutions = plan
            .files
            .iter()
            .map(|file| ConflictChoice {
                destination: file.destination.clone(),
                action: if file.remove {
                    Resolution::RemoveExcluded
                } else {
                    Resolution::Keep
                },
                observed_hash: file.existing_hash.clone(),
            })
            .collect();
        apply(&catalog, "sample", "1", resolutions).unwrap();
        assert!(!game.join("plugins/b.asi").exists());
        assert_eq!(fs::read(game.join("plugins/a.asi")).unwrap(), b"edited");
        assert_eq!(catalog.list_mods().unwrap()[0].status, "enabled");
    }
}
