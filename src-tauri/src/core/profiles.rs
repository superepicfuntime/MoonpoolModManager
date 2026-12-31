use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::catalog::Catalog;
use super::deployment::{ApplyRequest, PlanStatus};
use super::error::CoreError;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeploymentProfile {
    pub id: i64,
    pub name: String,
    pub game_path: Option<String>,
    pub runner: Option<String>,
    pub configured_runner: Option<String>,
    pub active: bool,
    pub mod_count: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileInput {
    pub name: String,
    pub game_path: Option<String>,
    #[serde(default, deserialize_with = "runner_value")]
    pub runner: Option<Option<String>>,
}

fn runner_value<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

impl Catalog {
    pub fn profiles(&self) -> Result<Vec<DeploymentProfile>, CoreError> {
        let connection = self.connect()?;
        let mut query = connection.prepare("SELECT p.id,p.name,pp.game_path,p.id=(SELECT id FROM active_profile),(SELECT COUNT(*) FROM profile_selections s WHERE s.profile_id=p.id) FROM profiles p LEFT JOIN profile_paths pp ON pp.profile_id=p.id ORDER BY p.id")?;
        let rows = query.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, bool>(3)?,
                row.get::<_, i64>(4)?,
            ))
        })?;
        let rows = rows.collect::<Result<Vec<_>, _>>()?;
        drop(query);
        rows.into_iter()
            .map(|(id, name, game_path, active, mod_count)| {
                let launch = super::launch::launch_settings(&connection, id)?;
                Ok(DeploymentProfile {
                    id,
                    name,
                    runner: launch
                        .target
                        .clone()
                        .or_else(|| super::launch::detected_launcher(game_path.as_deref())),
                    configured_runner: launch.target,
                    game_path,
                    active,
                    mod_count,
                })
            })
            .collect()
    }

    pub fn save_profile(
        &self,
        id: Option<i64>,
        input: ProfileInput,
    ) -> Result<DeploymentProfile, CoreError> {
        let name = input.name.trim();
        if name.is_empty() || name.len() > 80 {
            return Err(profile_error("profile name must be 1–80 characters"));
        }
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        if transaction
            .query_row(
                "SELECT 1 FROM profiles WHERE name=?1 COLLATE NOCASE AND id<>?2",
                params![name, id.unwrap_or(-1)],
                |_| Ok(()),
            )
            .optional()?
            .is_some()
        {
            return Err(profile_error("a profile already uses that name"));
        }
        let active = active_id(&transaction)?;
        let (current_game, staging): (Option<String>, Option<String>) = transaction.query_row(
            "SELECT game_path,staging_path FROM profile_paths WHERE profile_id=?1",
            [active],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let previous: Option<Option<String>> = if let Some(id) = id {
            Some(transaction.query_row("SELECT pp.game_path FROM profiles p JOIN profile_paths pp ON pp.profile_id=p.id WHERE p.id=?1", [id], |row| row.get(0)).optional()?.ok_or_else(|| profile_error("profile not found"))?)
        } else {
            None
        };
        let game = if input
            .game_path
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
        {
            super::settings::normalize_folder(input.game_path.as_deref(), "game folder")?
                .and_then(|path| path.to_str().map(str::to_owned))
        } else if id.is_some() {
            previous.clone().flatten()
        } else {
            current_game.clone()
        };
        if let (Some(staging), Some(game)) = (&staging, &game)
            && paths_overlap(staging, game)
        {
            return Err(profile_error(
                "staging and game folders cannot be the same or contain one another",
            ));
        }
        if let Some(id) = id
            && previous
                .as_ref()
                .is_some_and(|previous| !same_path(previous.as_deref(), game.as_deref()))
            && transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM file_ownership WHERE profile_id=?1)",
                [id],
                |row| row.get::<_, bool>(0),
            )?
        {
            return Err(profile_error(
                "disable deployed mods before changing this profile's game folder",
            ));
        }
        let id = if let Some(id) = id {
            transaction.execute("UPDATE profiles SET name=?1 WHERE id=?2", params![name, id])?;
            transaction.execute(
                "UPDATE profile_paths SET game_path=?1 WHERE profile_id=?2",
                params![game, id],
            )?;
            id
        } else {
            let id = transaction.query_row(
                "INSERT INTO profiles (name) VALUES (?1) RETURNING id",
                [name],
                |row| row.get(0),
            )?;
            transaction.execute(
                "INSERT INTO profile_paths (profile_id,staging_path,game_path) VALUES (?1,?2,?3)",
                params![id, staging, game],
            )?;
            id
        };
        let current_runner = runner(&transaction, active, current_game.as_deref())?;
        let requested_runner = input
            .runner
            .as_ref()
            .and_then(|value| value.as_deref())
            .map(|value| {
                super::launch::validate_launch_settings(super::launch::GameLaunchSettings {
                    target: Some(value.into()),
                    arguments: String::new(),
                })
            })
            .transpose()?
            .and_then(|settings| settings.target);
        if previous.is_none()
            && (same_path(current_game.as_deref(), game.as_deref())
                || same_runner(current_runner.as_deref(), requested_runner.as_deref()))
        {
            let key = launch_key(active);
            let new_key = launch_key(id);
            if key != new_key {
                let saved: Option<String> = transaction
                    .query_row("SELECT value FROM settings WHERE key=?1", [&key], |row| {
                        row.get(0)
                    })
                    .optional()?;
                if let Some(saved) = saved {
                    transaction.execute("INSERT INTO settings (key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![new_key, saved])?;
                }
            }
        } else if previous
            .as_ref()
            .is_some_and(|previous| !same_path(previous.as_deref(), game.as_deref()))
            && !same_runner(current_runner.as_deref(), requested_runner.as_deref())
        {
            transaction.execute("DELETE FROM settings WHERE key=?1", [launch_key(id)])?;
        }
        if let Some(runner) = input.runner {
            let existing = super::launch::launch_settings(&transaction, id)?;
            let settings =
                super::launch::validate_launch_settings(super::launch::GameLaunchSettings {
                    target: runner,
                    arguments: existing.arguments,
                })?;
            let value = serde_json::to_string(&settings)
                .map_err(|error| CoreError::Catalog(error.to_string()))?;
            transaction.execute("INSERT INTO settings (key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![launch_key(id), value])?;
        }
        transaction.commit()?;
        self.profiles()?
            .into_iter()
            .find(|profile| profile.id == id)
            .ok_or_else(|| profile_error("profile not found"))
    }

    pub fn remove_profile(&self, id: i64) -> Result<(), CoreError> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        if id == 1 || id == active_id(&transaction)? {
            return Err(profile_error(
                "the default and active profiles cannot be removed",
            ));
        }
        if transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM file_ownership WHERE profile_id=?1)",
            [id],
            |row| row.get::<_, bool>(0),
        )? {
            return Err(profile_error(
                "switch to this profile and disable its deployed mods before removing it",
            ));
        }
        if transaction.execute("DELETE FROM profiles WHERE id=?1", [id])? == 0 {
            return Err(profile_error("profile not found"));
        }
        transaction.execute("DELETE FROM settings WHERE key=?1", [launch_key(id)])?;
        transaction.commit()?;
        Ok(())
    }

    pub fn switch_profile(&self, target: i64, confirm: bool) -> Result<Vec<String>, CoreError> {
        if !confirm {
            return Err(profile_error("confirm switching deployment profiles"));
        }
        if self.deployment_guard()?.is_none() {
            return Err(profile_error(
                "wait for mod deployment to finish before switching profiles",
            ));
        }
        let _critical = self.begin_critical_operation()?;
        let connection = self.connect()?;
        let current = active_id(&connection)?;
        if current == target {
            return Ok(Vec::new());
        }
        let current_game: Option<String> = connection.query_row(
            "SELECT game_path FROM profile_paths WHERE profile_id=?1",
            [current],
            |row| row.get(0),
        )?;
        let target_game: Option<String> = connection
            .query_row(
                "SELECT game_path FROM profile_paths WHERE profile_id=?1",
                [target],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| profile_error("profile not found"))?;
        if connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM operation_journal WHERE state='pending')",
            [],
            |row| row.get::<_, bool>(0),
        )? {
            return Err(profile_error(
                "resolve pending deployment recovery before switching profiles",
            ));
        }
        let current_mods = order_selections(&connection, enabled_mods(&connection, current)?)?;
        for (mod_id, version) in &current_mods {
            connection.execute("INSERT INTO profile_selections (profile_id,mod_id,version) VALUES (?1,?2,?3) ON CONFLICT(profile_id,mod_id) DO UPDATE SET version=excluded.version", params![current, mod_id, version])?;
        }
        let mut target_mods = Vec::new();
        let mut missing = Vec::new();
        for (mod_id, version) in selections(&connection, target)? {
            if connection
                .query_row(
                    "SELECT 1 FROM mod_versions WHERE mod_id=?1 AND version=?2",
                    params![mod_id, version],
                    |_| Ok(()),
                )
                .optional()?
                .is_none()
            {
                missing.push(format!("{mod_id} {version}"));
            } else {
                target_mods.push((mod_id, version));
            }
        }
        let target_mods = order_selections(&connection, target_mods)?;
        let target_enabled = enabled_mods(&connection, target)?;
        let current_runner = runner(&connection, current, current_game.as_deref())?;
        let target_runner = runner(&connection, target, target_game.as_deref())?;
        let shared = same_path(current_game.as_deref(), target_game.as_deref())
            || same_runner(current_runner.as_deref(), target_runner.as_deref());
        drop(connection);
        if shared && self.game_launch()?.running {
            return Err(profile_error(
                "close the game before switching profiles that share its folder",
            ));
        }
        let mut disabled = Vec::new();
        if shared {
            for (mod_id, version) in current_mods.iter().rev() {
                if let Err(error) = self.disable_mod_inner(mod_id.clone(), false, true) {
                    let restored = restore(self, &disabled);
                    return Err(profile_error(format!(
                        "could not switch profiles: {error}{restored}"
                    )));
                }
                disabled.push((mod_id.clone(), version.clone()));
            }
        }
        set_active(self, target)?;
        let mut deployed: Vec<String> = Vec::new();
        for (mod_id, version) in &target_mods {
            if target_enabled
                .iter()
                .any(|(id, current)| id == mod_id && current == version)
            {
                continue;
            }
            if let Err(error) = self.apply_deployment(ApplyRequest {
                mod_id: mod_id.clone(),
                version: version.clone(),
                resolutions: Vec::new(),
            }) {
                let detail = self
                    .plan_deployment(mod_id.clone(), version.clone())
                    .ok()
                    .and_then(|plan| {
                        plan.files
                            .into_iter()
                            .find(|file| {
                                matches!(
                                    file.status,
                                    PlanStatus::Unowned
                                        | PlanStatus::Edited
                                        | PlanStatus::OtherMod
                                        | PlanStatus::Unsafe
                                )
                            })
                            .map(|file| format!(" ({}: {})", file.destination, file.detail))
                    })
                    .unwrap_or_default();
                let mut recovery = String::new();
                for id in deployed.iter().rev() {
                    if let Err(error) = self.disable_mod_inner(id.clone(), false, true) {
                        recovery.push_str(&format!("; could not undo {id}: {error}"));
                    }
                }
                if let Err(error) = set_active(self, current) {
                    recovery.push_str(&format!(
                        "; could not restore the previous profile: {error}"
                    ));
                } else if shared {
                    recovery.push_str(&restore(self, &disabled));
                }
                return Err(profile_error(format!(
                    "could not deploy {mod_id} for the new profile: {error}{detail}{recovery}"
                )));
            }
            deployed.push(mod_id.clone());
        }
        Ok(missing)
    }
}

pub(super) fn active_id(connection: &Connection) -> Result<i64, CoreError> {
    connection
        .query_row("SELECT id FROM active_profile", [], |row| row.get(0))
        .map_err(CoreError::from)
}

pub(super) fn launch_key(id: i64) -> String {
    if id == 1 {
        "game_launch".into()
    } else {
        format!("game_launch:{id}")
    }
}

fn set_active(catalog: &Catalog, id: i64) -> Result<(), CoreError> {
    catalog.connect()?.execute("INSERT INTO settings (key,value) VALUES ('active_profile',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [id])?;
    Ok(())
}

fn selections(connection: &Connection, id: i64) -> Result<Vec<(String, String)>, CoreError> {
    let mut query = connection.prepare(
        "SELECT mod_id,version FROM profile_selections WHERE profile_id=?1 ORDER BY mod_id",
    )?;
    query
        .query_map([id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(CoreError::from)
}

fn order_selections(
    connection: &Connection,
    items: Vec<(String, String)>,
) -> Result<Vec<(String, String)>, CoreError> {
    use std::collections::{HashMap, HashSet};
    let mut dependencies = HashMap::new();
    for (id, version) in &items {
        let version_id = super::dependencies::version_id(connection, id, version)?;
        dependencies.insert(
            id.to_ascii_lowercase(),
            super::dependencies::dependencies(connection, version_id)?
                .into_iter()
                .map(|item| item.id.to_ascii_lowercase())
                .collect::<Vec<_>>(),
        );
    }
    fn visit(
        id: &str,
        items: &[(String, String)],
        dependencies: &HashMap<String, Vec<String>>,
        visited: &mut HashSet<String>,
        ordered: &mut Vec<(String, String)>,
    ) {
        if !visited.insert(id.to_owned()) {
            return;
        }
        if let Some(item) = items
            .iter()
            .find(|(item, _)| item.to_ascii_lowercase() == id)
        {
            if let Some(required) = dependencies.get(id) {
                for dependency in required {
                    visit(dependency, items, dependencies, visited, ordered);
                }
            }
            ordered.push(item.clone());
        }
    }
    let mut visited = HashSet::new();
    let mut ordered = Vec::new();
    for (id, _) in &items {
        visit(
            &id.to_ascii_lowercase(),
            &items,
            &dependencies,
            &mut visited,
            &mut ordered,
        );
    }
    Ok(ordered)
}

fn enabled_mods(connection: &Connection, id: i64) -> Result<Vec<(String, String)>, CoreError> {
    let mut query = connection.prepare("SELECT v.mod_id,v.version FROM mod_versions v JOIN deployments d ON d.version_id=v.id WHERE d.profile_id=?1 AND d.status='enabled' ORDER BY v.mod_id")?;
    query
        .query_map([id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(CoreError::from)
}

fn restore(catalog: &Catalog, mods: &[(String, String)]) -> String {
    let mut errors = String::new();
    for (mod_id, version) in mods.iter().rev() {
        if let Err(error) = catalog.apply_deployment(ApplyRequest {
            mod_id: mod_id.clone(),
            version: version.clone(),
            resolutions: Vec::new(),
        }) {
            errors.push_str(&format!("; could not restore {mod_id}: {error}"));
        }
    }
    errors
}

fn same_path(left: Option<&str>, right: Option<&str>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => {
            if let (Ok(left), Ok(right)) = (dunce::canonicalize(left), dunce::canonicalize(right)) {
                return left == right
                    || left
                        .to_string_lossy()
                        .eq_ignore_ascii_case(&right.to_string_lossy());
            }

            left.eq_ignore_ascii_case(right)
        }
        (None, None) => true,
        _ => false,
    }
}

fn runner(
    connection: &Connection,
    id: i64,
    game: Option<&str>,
) -> Result<Option<String>, CoreError> {
    let settings = super::launch::launch_settings(connection, id)?;
    Ok(settings
        .target
        .or_else(|| super::launch::detected_launcher(game)))
}

fn same_runner(left: Option<&str>, right: Option<&str>) -> bool {
    match (left, right) {
        (Some(left), Some(right))
            if left.starts_with("steam://") || right.starts_with("steam://") =>
        {
            left == right
        }
        (Some(left), Some(right)) => {
            let normalize = |value: &str| {
                let path = Path::new(value);
                super::launch::runner_for_launcher(path)
                    .map(|runner| path.with_file_name(runner).to_string_lossy().into_owned())
                    .unwrap_or_else(|| value.to_owned())
            };
            same_path(Some(&normalize(left)), Some(&normalize(right)))
        }
        _ => false,
    }
}

fn paths_overlap(left: &str, right: &str) -> bool {
    let left = Path::new(left);
    let right = Path::new(right);
    left.starts_with(right) || right.starts_with(left)
}

fn profile_error(message: impl Into<String>) -> CoreError {
    CoreError::InvalidPath {
        field: "deployment profile",
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::catalog::catalog_path;
    use crate::core::settings::Settings;
    use sha2::{Digest, Sha256};

    fn setup() -> (
        tempfile::TempDir,
        Catalog,
        std::path::PathBuf,
        std::path::PathBuf,
    ) {
        let root = tempfile::tempdir().unwrap();
        let staging = root.path().join("staging");
        let game = root.path().join("game");
        std::fs::create_dir(&staging).unwrap();
        std::fs::create_dir(&game).unwrap();
        let catalog = Catalog::new(catalog_path(&root.path().join("data")));
        catalog
            .save_settings(Settings {
                staging_path: Some(staging.to_string_lossy().into()),
                game_path: Some(game.to_string_lossy().into()),
            })
            .unwrap();
        let connection = catalog.connect().unwrap();
        for id in ["first", "second"] {
            let relative = format!("plugins/{id}.asi");
            let staged = staging.join(id).join("1/payload").join(&relative);
            std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
            let bytes = id.as_bytes();
            std::fs::write(&staged, bytes).unwrap();
            connection
                .execute(
                    "INSERT INTO mods (id,name,source_type) VALUES (?1,?2,'archive')",
                    params![id, id],
                )
                .unwrap();
            let version = connection.query_row("INSERT INTO mod_versions (mod_id,version,payload_path) VALUES (?1,'1',?2) RETURNING id", params![id, format!("{id}/1/payload")], |row| row.get::<_, i64>(0)).unwrap();
            let hash = Sha256::digest(bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            connection.execute("INSERT INTO version_files (version_id,relative_path,destination,sha256,size_bytes,explicit_destination) VALUES (?1,?2,?3,?4,?5,1)", params![version, relative, relative, hash, bytes.len() as i64]).unwrap();
        }
        (root, catalog, staging, game)
    }

    fn apply(catalog: &Catalog, id: &str) {
        catalog
            .apply_deployment(ApplyRequest {
                mod_id: id.into(),
                version: "1".into(),
                resolutions: Vec::new(),
            })
            .unwrap();
    }

    #[test]
    fn same_game_profiles_switch_selections_and_restore_previous_mods() {
        let (_root, catalog, _staging, game) = setup();
        apply(&catalog, "first");
        assert!(game.join("plugins/first.asi").is_file());
        let profile = catalog
            .save_profile(
                None,
                ProfileInput {
                    name: "Alternate".into(),
                    game_path: None,
                    runner: None,
                },
            )
            .unwrap();
        assert_eq!(profile.game_path, catalog.settings().unwrap().game_path);
        assert_eq!(catalog.profiles().unwrap()[0].mod_count, 1);
        assert!(catalog.switch_profile(profile.id, false).is_err());
        assert!(catalog.switch_profile(profile.id, true).unwrap().is_empty());
        assert!(!game.join("plugins/first.asi").exists());
        assert!(catalog.profiles().unwrap()[1].active);
        apply(&catalog, "second");
        assert!(game.join("plugins/second.asi").is_file());
        catalog.switch_profile(1, true).unwrap();
        assert!(game.join("plugins/first.asi").is_file());
        assert!(!game.join("plugins/second.asi").exists());
        assert_eq!(catalog.profiles().unwrap()[1].mod_count, 1);
        catalog.switch_profile(profile.id, true).unwrap();
        assert!(game.join("plugins/second.asi").is_file());
        assert!(!game.join("plugins/first.asi").exists());
    }

    #[test]
    fn separate_game_profiles_keep_their_deployments_and_launch_settings() {
        let (root, catalog, _staging, first_game) = setup();
        let second_game = root.path().join("second-game");
        std::fs::create_dir(&second_game).unwrap();
        let launcher = first_game.join("tequila-launcher.exe");
        std::fs::write(&launcher, []).unwrap();
        catalog
            .save_game_launch(crate::core::launch::GameLaunchSettings {
                target: Some(launcher.to_string_lossy().into()),
                arguments: "--first".into(),
            })
            .unwrap();
        apply(&catalog, "first");
        let profile = catalog
            .save_profile(
                None,
                ProfileInput {
                    name: "Second runner".into(),
                    game_path: Some(second_game.to_string_lossy().into()),
                    runner: None,
                },
            )
            .unwrap();
        catalog.switch_profile(profile.id, true).unwrap();
        assert!(first_game.join("plugins/first.asi").is_file());
        assert!(catalog.game_launch().unwrap().configured_target.is_none());
        apply(&catalog, "second");
        assert!(second_game.join("plugins/second.asi").is_file());
        assert!(catalog.remove_profile(profile.id).is_err());
        catalog.switch_profile(1, true).unwrap();
        assert_eq!(catalog.game_launch().unwrap().arguments, "--first");
        assert!(first_game.join("plugins/first.asi").is_file());
        assert!(second_game.join("plugins/second.asi").is_file());
    }

    #[test]
    fn failed_profile_switch_restores_previous_selection_and_never_overwrites_unowned_files() {
        let (_root, catalog, _staging, game) = setup();
        apply(&catalog, "first");
        let profile = catalog
            .save_profile(
                None,
                ProfileInput {
                    name: "Alternate".into(),
                    game_path: None,
                    runner: None,
                },
            )
            .unwrap();
        catalog.switch_profile(profile.id, true).unwrap();
        apply(&catalog, "second");
        catalog.switch_profile(1, true).unwrap();
        std::fs::write(game.join("plugins/second.asi"), "unowned").unwrap();
        let error = catalog
            .switch_profile(profile.id, true)
            .unwrap_err()
            .to_string();
        assert!(error.to_ascii_lowercase().contains("unowned"), "{error}");
        assert_eq!(
            std::fs::read_to_string(game.join("plugins/second.asi")).unwrap(),
            "unowned"
        );
        assert!(game.join("plugins/first.asi").is_file());
        assert!(catalog.profiles().unwrap()[0].active);
    }

    #[test]
    fn same_runner_with_different_folders_suspends_old_mods_and_keeps_the_runner() {
        let (root, catalog, _staging, first_game) = setup();
        let second_game = root.path().join("second-game");
        std::fs::create_dir(&second_game).unwrap();
        let runner = first_game.join("tequila-launcher.exe");
        std::fs::write(&runner, []).unwrap();
        std::fs::write(first_game.join("tequila.exe"), []).unwrap();
        catalog
            .save_game_launch(super::super::launch::GameLaunchSettings {
                target: Some(runner.to_string_lossy().into()),
                arguments: "--first".into(),
            })
            .unwrap();
        apply(&catalog, "first");
        let profile = catalog
            .save_profile(
                None,
                ProfileInput {
                    name: "Same runner".into(),
                    game_path: Some(second_game.to_string_lossy().into()),
                    runner: Some(Some(runner.to_string_lossy().into())),
                },
            )
            .unwrap();
        assert_eq!(profile.runner, Some(runner.to_string_lossy().into()));
        assert_eq!(profile.configured_runner, profile.runner);
        catalog.switch_profile(profile.id, true).unwrap();
        assert!(!first_game.join("plugins/first.asi").exists());
        assert_eq!(
            catalog.game_launch().unwrap().configured_target,
            Some(runner.to_string_lossy().into())
        );
        assert_eq!(catalog.game_launch().unwrap().arguments, "--first");
        apply(&catalog, "second");
        assert!(second_game.join("plugins/second.asi").is_file());
        catalog.switch_profile(1, true).unwrap();
        assert!(first_game.join("plugins/first.asi").is_file());
        assert!(!second_game.join("plugins/second.asi").exists());
    }

    #[test]
    fn launcher_and_runner_names_identify_the_same_installation() {
        assert!(same_runner(
            Some("D:\\game\\tequila-launcher.exe"),
            Some("D:\\game\\tequila.exe")
        ));
        assert!(!same_runner(
            Some("D:\\first\\tequila-launcher.exe"),
            Some("D:\\second\\tequila.exe")
        ));
    }
}
