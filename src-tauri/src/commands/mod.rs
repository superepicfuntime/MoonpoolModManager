use std::sync::Mutex;

use serde::Serialize;
use tauri::Manager;
use tauri::State;
use tauri_plugin_opener::OpenerExt;

use crate::core::catalog::Catalog;
use crate::core::configuration::{ImportConfigurationResult, ModListItem};
use crate::core::dependencies::Dependency;
use crate::core::deployment::{ApplyRequest, DeploymentPlan, DeploymentResult};
use crate::core::editing::{ModEdit, ModEditData};
use crate::core::error::CoreError;
use crate::core::exclusions::Exclusions;
use crate::core::folder_updates::FolderUpdate;
use crate::core::git_sources::GitClient;
use crate::core::github::GithubClient;
use crate::core::github::{Release, UpdateResult};
use crate::core::github_auth::{self, GithubAuthStatus};
use crate::core::history::{
    DashboardSummary, ErrorHistoryItem, HistoryItem, RollbackCandidate, RollbackResult, VersionInfo,
};
use crate::core::import::{CatalogMod, ImportDecision, Inspection, SourceKind, StageRequest};
use crate::core::launch::{GameLaunch, GameLaunchSettings};
use crate::core::mod_settings::{
    ModSettingBackup, ModSettingBackupRequest, ModSettingFile, ModSettingPreview, ModSettingReset,
    ModSettingSave,
};
use crate::core::profiles::{DeploymentProfile, ProfileInput};
use crate::core::settings::Settings;
use crate::core::staging_repair::StagingIssue;

pub struct CatalogState(pub Mutex<Catalog>);

#[tauri::command]
pub async fn discover_mods(
    query: String,
    page: Option<usize>,
    source: Option<String>,
    state: State<'_, CatalogState>,
) -> Result<crate::core::discovery::DiscoveryResult, CommandError> {
    let catalog = state
        .0
        .lock()
        .map_err(|_| CommandError {
            code: "catalog_unavailable".into(),
            message: "The catalog is currently unavailable.".into(),
        })?
        .clone();
    background(move || {
        let mut result = crate::core::discovery::discover(
            &query,
            page.unwrap_or(1),
            source.as_deref().unwrap_or(""),
            &catalog.discovery,
        )?;
        crate::core::discovery::installed(&mut result, &catalog.list_mods()?);
        Ok(result)
    })
    .await
}

#[tauri::command]
pub async fn check_app_update(
    state: State<'_, crate::core::app_update::Updater>,
) -> Result<Option<crate::core::app_update::AppUpdate>, CommandError> {
    let directory = state.directory.clone();
    background(move || {
        crate::core::app_update::Updater::new(directory).check(&GithubClient::new()?)
    })
    .await
}

#[tauri::command]
pub async fn download_app_update(
    state: State<'_, crate::core::app_update::Updater>,
    update: crate::core::app_update::AppUpdate,
) -> Result<(), CommandError> {
    let directory = state.directory.clone();
    let client = GithubClient::new().map_err(report)?;
    let prepared = background(move || {
        let updater = crate::core::app_update::Updater::new(directory);
        updater.prepare(&client, update)?;
        updater
            .prepared
            .into_inner()
            .map_err(|_| CoreError::Update("the updater is unavailable".into()))?
            .ok_or_else(|| CoreError::Update("the update was not prepared".into()))
    })
    .await?;
    state.store(prepared).map_err(report)
}

#[tauri::command]
pub async fn install_app_update(
    app: tauri::AppHandle,
    state: State<'_, crate::core::app_update::Updater>,
    version: String,
) -> Result<(), CommandError> {
    state.install(&version).map_err(report)?;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(250));
        app.exit(0);
    });
    Ok(())
}

#[tauri::command(async)]
pub fn get_app_update_error(
    state: State<'_, crate::core::app_update::Updater>,
) -> Result<Option<String>, CommandError> {
    state.take_error().map_err(report)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    pub code: String,
    pub message: String,
}

impl From<CoreError> for CommandError {
    fn from(error: CoreError) -> Self {
        Self {
            code: match &error {
                CoreError::Catalog(_) => "catalog",
                CoreError::InvalidPath { .. } => "invalid_path",
                CoreError::PathAccess { .. } => "path_access",
                CoreError::InvalidImport(_) => "invalid_import",
                CoreError::ImportNotFound(_) => "import_not_found",
                CoreError::ImportIo(_) => "import_io",
                CoreError::Io(_) => "io",
                CoreError::Deployment(_) => "deployment",
                CoreError::Github(_) => "github",
                CoreError::Update(_) => "update",
            }
            .into(),
            message: error.to_string(),
        }
    }
}

fn with_catalog<T>(
    state: &CatalogState,
    operation: impl FnOnce(&Catalog) -> Result<T, CoreError>,
) -> Result<T, CommandError> {
    let catalog = state.0.lock().map_err(|_| CommandError {
        code: "catalog_unavailable".into(),
        message: "The catalog is currently unavailable.".into(),
    })?;
    operation(&catalog).map_err(report)
}

fn with_critical_catalog<T>(
    state: &CatalogState,
    operation: impl FnOnce(&Catalog) -> Result<T, CoreError>,
) -> Result<T, CommandError> {
    with_catalog(state, |catalog| {
        let _critical = catalog.begin_critical_operation()?;
        operation(catalog)
    })
}

#[tauri::command(async)]
pub fn get_settings(state: State<'_, CatalogState>) -> Result<Settings, CommandError> {
    with_catalog(&state, Catalog::settings)
}

#[tauri::command(async)]
pub fn get_profiles(
    state: State<'_, CatalogState>,
) -> Result<Vec<DeploymentProfile>, CommandError> {
    with_catalog(&state, Catalog::profiles)
}

#[tauri::command(async)]
pub fn save_profile(
    state: State<'_, CatalogState>,
    id: Option<i64>,
    input: ProfileInput,
) -> Result<DeploymentProfile, CommandError> {
    with_critical_catalog(&state, |catalog| catalog.save_profile(id, input))
}

#[tauri::command(async)]
pub fn remove_profile(state: State<'_, CatalogState>, id: i64) -> Result<(), CommandError> {
    with_critical_catalog(&state, |catalog| catalog.remove_profile(id))
}

#[tauri::command(async)]
pub fn switch_profile(
    state: State<'_, CatalogState>,
    id: i64,
    confirm: bool,
) -> Result<Vec<String>, CommandError> {
    with_catalog(&state, |catalog| catalog.switch_profile(id, confirm))
}

#[tauri::command(async)]
pub fn open_logs(app: tauri::AppHandle) -> Result<(), CommandError> {
    let path = app
        .path()
        .app_log_dir()
        .map_err(|error| report(CoreError::Io(error.to_string())))?;
    std::fs::create_dir_all(&path).map_err(|error| report(error.into()))?;
    let path = path.to_str().ok_or_else(|| {
        report(CoreError::InvalidImport(
            "the logs folder is not valid Unicode".into(),
        ))
    })?;
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|error| report(CoreError::Io(error.to_string())))
}

#[tauri::command(async)]
pub fn classify_import_path(path: String) -> Result<SourceKind, CommandError> {
    crate::core::import::classify_path(&path).map_err(report)
}

#[tauri::command(async)]
pub fn get_ownership_conflicts(
    state: State<'_, CatalogState>,
) -> Result<Vec<crate::core::ownership::OwnershipConflict>, CommandError> {
    with_catalog(&state, Catalog::ownership_conflicts)
}

#[tauri::command(async)]
pub fn open_mod_folder(
    app: tauri::AppHandle,
    state: State<'_, CatalogState>,
    mod_id: String,
    version: String,
    source: bool,
) -> Result<(), CommandError> {
    let path = with_catalog(&state, |catalog| {
        catalog.mod_folder(&mod_id, &version, source)
    })?;
    let path = path.to_str().ok_or_else(|| {
        report(CoreError::InvalidImport(
            "the folder path is not valid Unicode".into(),
        ))
    })?;
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|error| report(CoreError::Io(error.to_string())))
}

#[tauri::command(async)]
pub fn export_catalog(state: State<'_, CatalogState>, path: String) -> Result<(), CommandError> {
    with_catalog(&state, |catalog| catalog.export_catalog(path))
}

#[tauri::command(async)]
pub fn import_catalog(
    state: State<'_, CatalogState>,
    path: String,
    confirm: bool,
) -> Result<(), CommandError> {
    with_critical_catalog(&state, |catalog| catalog.import_catalog(path, confirm))
}

#[tauri::command]
pub async fn github_auth_status() -> Result<GithubAuthStatus, CommandError> {
    background(github_auth::status).await
}

#[tauri::command]
pub async fn github_auth_login() -> Result<GithubAuthStatus, CommandError> {
    background(github_auth::login).await
}

#[tauri::command]
pub async fn github_auth_logout() -> Result<GithubAuthStatus, CommandError> {
    background(github_auth::logout).await
}

#[tauri::command(async)]
pub fn export_configuration(
    state: State<'_, CatalogState>,
    path: String,
) -> Result<(), CommandError> {
    with_catalog(&state, |catalog| catalog.export_configuration(path))
}

#[tauri::command(async)]
pub fn import_configuration(
    state: State<'_, CatalogState>,
    path: String,
    confirm: bool,
) -> Result<ImportConfigurationResult, CommandError> {
    with_critical_catalog(&state, |catalog| {
        catalog.import_configuration(path, confirm)
    })
}

#[tauri::command(async)]
pub fn get_setup_attention(state: State<'_, CatalogState>) -> Result<bool, CommandError> {
    with_catalog(&state, Catalog::setup_attention)
}

#[tauri::command(async)]
pub fn get_strategy(state: State<'_, CatalogState>) -> Result<String, CommandError> {
    with_catalog(&state, Catalog::strategy)
}

#[tauri::command(async)]
pub fn set_strategy(
    state: State<'_, CatalogState>,
    strategy: String,
) -> Result<String, CommandError> {
    with_critical_catalog(&state, |catalog| catalog.set_strategy(strategy))
}

#[tauri::command(async)]
pub fn save_settings(
    state: State<'_, CatalogState>,
    settings: Settings,
) -> Result<Settings, CommandError> {
    with_critical_catalog(&state, |catalog| catalog.save_settings(settings))
}

#[tauri::command]
pub async fn get_game_launch(state: State<'_, CatalogState>) -> Result<GameLaunch, CommandError> {
    background_catalog_operation(state, |catalog| catalog.game_launch()).await
}

#[tauri::command(async)]
pub fn save_game_launch(
    state: State<'_, CatalogState>,
    settings: GameLaunchSettings,
) -> Result<GameLaunch, CommandError> {
    with_catalog(&state, |catalog| catalog.save_game_launch(settings))
}

#[tauri::command(async)]
pub fn launch_game(state: State<'_, CatalogState>) -> Result<(), CommandError> {
    with_catalog(&state, Catalog::launch_game)
}

#[tauri::command(async)]
pub fn inspect_import(
    state: State<'_, CatalogState>,
    path: String,
    source: SourceKind,
) -> Result<Inspection, CommandError> {
    with_catalog(&state, |catalog| catalog.inspect_import(path, source))
}

#[tauri::command(async)]
pub fn inspect_loader(
    state: State<'_, CatalogState>,
    path: String,
) -> Result<Inspection, CommandError> {
    with_catalog(&state, |catalog| catalog.inspect_loader(path))
}

#[tauri::command(async)]
pub fn get_import_decisions(
    state: State<'_, CatalogState>,
    mod_id: String,
    paths: Vec<String>,
) -> Result<std::collections::HashMap<String, ImportDecision>, CommandError> {
    with_catalog(&state, |catalog| catalog.import_decisions(mod_id, paths))
}

#[tauri::command(async)]
pub fn stage_import(
    state: State<'_, CatalogState>,
    request: StageRequest,
) -> Result<CatalogMod, CommandError> {
    with_catalog(&state, |catalog| catalog.stage_import(request))
}

#[tauri::command(async)]
pub fn discard_import(state: State<'_, CatalogState>, token: String) -> Result<(), CommandError> {
    with_catalog(&state, |catalog| catalog.discard_import(&token))
}

#[tauri::command(async)]
pub fn list_mods(
    state: State<'_, CatalogState>,
    refresh: Option<bool>,
) -> Result<Vec<CatalogMod>, CommandError> {
    with_catalog(&state, |catalog| {
        catalog.list_mods_refreshed(refresh.unwrap_or(false))
    })
}

#[tauri::command]
pub async fn folder_updates(
    state: State<'_, CatalogState>,
) -> Result<std::collections::HashMap<String, FolderUpdate>, CommandError> {
    background_catalog_operation(state, |catalog| catalog.folder_updates()).await
}

#[tauri::command(async)]
pub fn edit_mod(
    state: State<'_, CatalogState>,
    mod_id: String,
    id: String,
    name: String,
) -> Result<(), CommandError> {
    with_critical_catalog(&state, |catalog| catalog.edit_mod(mod_id, id, name))
}

#[tauri::command(async)]
pub fn mod_edit_data(
    state: State<'_, CatalogState>,
    mod_id: String,
) -> Result<ModEditData, CommandError> {
    with_catalog(&state, |catalog| catalog.mod_edit_data(mod_id))
}

#[tauri::command(async)]
pub fn save_mod_edit(state: State<'_, CatalogState>, edit: ModEdit) -> Result<(), CommandError> {
    with_critical_catalog(&state, |catalog| catalog.save_mod_edit(edit))
}

#[tauri::command(async)]
pub fn mod_settings(
    state: State<'_, CatalogState>,
    mod_id: String,
    version: String,
) -> Result<Vec<ModSettingFile>, CommandError> {
    with_catalog(&state, |catalog| catalog.mod_settings(mod_id, version))
}

#[tauri::command(async)]
pub fn preferred_mod_setting(
    state: State<'_, CatalogState>,
    mod_id: String,
) -> Result<Option<String>, CommandError> {
    with_catalog(&state, |catalog| catalog.preferred_mod_setting(mod_id))
}

#[tauri::command(async)]
pub fn set_preferred_mod_setting(
    state: State<'_, CatalogState>,
    mod_id: String,
    path: Option<String>,
) -> Result<(), CommandError> {
    with_catalog(&state, |catalog| {
        catalog.set_preferred_mod_setting(mod_id, path)
    })
}

#[tauri::command]
pub fn auto_merge_mod_settings(
    state: State<'_, CatalogState>,
    mod_id: String,
) -> Result<bool, CommandError> {
    with_catalog(&state, |catalog| catalog.auto_merge_mod_settings(mod_id))
}

#[tauri::command]
pub fn set_auto_merge_mod_settings(
    state: State<'_, CatalogState>,
    mod_id: String,
    enabled: bool,
) -> Result<(), CommandError> {
    with_catalog(&state, |catalog| {
        catalog.set_auto_merge_mod_settings(mod_id, enabled)
    })
}

#[tauri::command(async)]
pub fn save_mod_setting(
    state: State<'_, CatalogState>,
    save: ModSettingSave,
) -> Result<ModSettingFile, CommandError> {
    with_catalog(&state, |catalog| catalog.save_mod_setting(save))
}

#[tauri::command(async)]
pub fn reset_mod_setting(
    state: State<'_, CatalogState>,
    reset: ModSettingReset,
) -> Result<ModSettingFile, CommandError> {
    with_catalog(&state, |catalog| catalog.reset_mod_setting(reset))
}

#[tauri::command(async)]
pub fn merge_mod_setting(
    state: State<'_, CatalogState>,
    merge: ModSettingReset,
) -> Result<ModSettingFile, CommandError> {
    with_catalog(&state, |catalog| catalog.merge_mod_setting(merge))
}

#[tauri::command(async)]
pub fn rollback_candidates(
    state: State<'_, CatalogState>,
    mod_id: Option<String>,
) -> Result<Vec<RollbackCandidate>, CommandError> {
    with_catalog(&state, |catalog| catalog.rollback_candidates(mod_id))
}

#[tauri::command(async)]
pub fn rollback_mods(
    state: State<'_, CatalogState>,
    mod_id: Option<String>,
    confirm: bool,
) -> Result<RollbackResult, CommandError> {
    with_catalog(&state, |catalog| catalog.rollback_mods(mod_id, confirm))
}

#[tauri::command(async)]
pub fn export_mod_list(state: State<'_, CatalogState>, path: String) -> Result<(), CommandError> {
    with_catalog(&state, |catalog| catalog.export_mod_list(path))
}

#[tauri::command(async)]
pub fn import_mod_list(
    state: State<'_, CatalogState>,
    path: String,
) -> Result<Vec<ModListItem>, CommandError> {
    with_catalog(&state, |catalog| catalog.import_mod_list(path))
}

#[tauri::command(async)]
pub fn preview_mod_setting_merge(
    state: State<'_, CatalogState>,
    mod_id: String,
    version: String,
    path: String,
    expected_hash: Option<String>,
) -> Result<ModSettingPreview, CommandError> {
    with_catalog(&state, |catalog| {
        catalog.preview_mod_setting_merge(mod_id, version, path, expected_hash)
    })
}

#[tauri::command(async)]
pub fn mod_setting_backups(
    state: State<'_, CatalogState>,
    mod_id: String,
    version: String,
    path: String,
) -> Result<Vec<ModSettingBackup>, CommandError> {
    with_catalog(&state, |catalog| {
        catalog.mod_setting_backups(mod_id, version, path)
    })
}

#[tauri::command(async)]
pub fn preview_mod_setting_backup(
    state: State<'_, CatalogState>,
    request: ModSettingBackupRequest,
) -> Result<ModSettingPreview, CommandError> {
    with_catalog(&state, |catalog| {
        catalog.preview_mod_setting_backup(request)
    })
}

#[tauri::command(async)]
pub fn restore_mod_setting_backup(
    state: State<'_, CatalogState>,
    request: ModSettingBackupRequest,
) -> Result<ModSettingFile, CommandError> {
    with_catalog(&state, |catalog| {
        catalog.restore_mod_setting_backup(request)
    })
}

#[tauri::command(async)]
pub fn plan_deployment(
    state: State<'_, CatalogState>,
    mod_id: String,
    version: String,
) -> Result<DeploymentPlan, CommandError> {
    with_catalog(&state, |catalog| catalog.plan_deployment(mod_id, version))
}

#[tauri::command]
pub async fn verify_deployments(
    state: State<'_, CatalogState>,
) -> Result<std::collections::HashMap<String, Vec<String>>, CommandError> {
    background_catalog_operation(state, |catalog| catalog.verify_deployments()).await
}

#[tauri::command(async)]
pub fn staging_issues(
    state: State<'_, CatalogState>,
    mod_id: String,
    version: String,
) -> Result<Vec<StagingIssue>, CommandError> {
    with_catalog(&state, |catalog| catalog.staging_issues(mod_id, version))
}

#[tauri::command(async)]
pub fn reset_staging(
    state: State<'_, CatalogState>,
    mod_id: String,
    version: String,
    confirm: bool,
) -> Result<usize, CommandError> {
    with_catalog(&state, |catalog| {
        catalog.reset_staging(mod_id, version, confirm)
    })
}

#[tauri::command(async)]
pub fn apply_deployment(
    state: State<'_, CatalogState>,
    request: ApplyRequest,
) -> Result<DeploymentResult, CommandError> {
    with_catalog(&state, |catalog| catalog.apply_deployment(request))
}

#[tauri::command(async)]
pub fn disable_mod(
    state: State<'_, CatalogState>,
    mod_id: String,
    keep_edits: bool,
) -> Result<(), CommandError> {
    with_catalog(&state, |catalog| catalog.disable_mod(mod_id, keep_edits))
}

#[tauri::command(async)]
pub fn get_history(
    state: State<'_, CatalogState>,
    mod_id: Option<String>,
) -> Result<Vec<HistoryItem>, CommandError> {
    with_catalog(&state, |catalog| catalog.history(mod_id))
}

#[tauri::command(async)]
pub fn record_error(
    state: State<'_, CatalogState>,
    source: String,
    message: String,
    mod_id: Option<String>,
    minor: bool,
) -> Result<(), CommandError> {
    with_catalog(&state, |catalog| {
        catalog.record_error(source, message, mod_id, minor)
    })
}

#[tauri::command(async)]
pub fn get_errors(state: State<'_, CatalogState>) -> Result<Vec<ErrorHistoryItem>, CommandError> {
    with_catalog(&state, Catalog::errors)
}

#[tauri::command(async)]
pub fn clear_errors(state: State<'_, CatalogState>) -> Result<(), CommandError> {
    with_catalog(&state, Catalog::clear_errors)
}

#[tauri::command(async)]
pub fn clear_error(state: State<'_, CatalogState>, id: i64) -> Result<(), CommandError> {
    with_catalog(&state, |catalog| catalog.clear_error(id))
}

#[tauri::command(async)]
pub fn import_compat(state: State<'_, CatalogState>, path: String) -> Result<String, CommandError> {
    with_catalog(&state, |catalog| catalog.import_compat(path))
}

#[tauri::command(async)]
pub fn compat_folder(state: State<'_, CatalogState>) -> Result<String, CommandError> {
    with_catalog(&state, Catalog::compat_folder)
}

#[tauri::command(async)]
pub fn get_dashboard(state: State<'_, CatalogState>) -> Result<DashboardSummary, CommandError> {
    with_catalog(&state, Catalog::dashboard)
}

#[tauri::command(async)]
pub fn get_versions(
    state: State<'_, CatalogState>,
    mod_id: String,
) -> Result<Vec<VersionInfo>, CommandError> {
    with_catalog(&state, |catalog| catalog.versions(mod_id))
}

#[tauri::command(async)]
pub fn cleanup_usage(
    state: State<'_, CatalogState>,
) -> Result<crate::core::removal::CleanupUsage, CommandError> {
    with_catalog(&state, Catalog::cleanup_usage)
}

#[tauri::command(async)]
pub fn cleanup_old_versions(
    state: State<'_, CatalogState>,
    confirm: bool,
) -> Result<Vec<String>, CommandError> {
    with_catalog(&state, |catalog| catalog.cleanup_old_versions(confirm))
}

#[tauri::command(async)]
pub fn remove_version(
    state: State<'_, CatalogState>,
    mod_id: String,
    version: String,
    confirm: bool,
) -> Result<(), CommandError> {
    with_catalog(&state, |catalog| {
        catalog.remove_version(mod_id, version, confirm)
    })
}

#[tauri::command(async)]
pub fn remove_mod(
    state: State<'_, CatalogState>,
    mod_id: String,
    confirm: bool,
    keep_edits: bool,
) -> Result<(), CommandError> {
    with_catalog(&state, |catalog| {
        catalog.remove_mod(mod_id, confirm, keep_edits)
    })
}

async fn background_catalog_operation<T: Send + 'static>(
    state: State<'_, CatalogState>,
    operation: impl FnOnce(Catalog) -> Result<T, CoreError> + Send + 'static,
) -> Result<T, CommandError> {
    let catalog = state
        .0
        .lock()
        .map_err(|_| CommandError {
            code: "catalog_unavailable".into(),
            message: "The catalog is currently unavailable.".into(),
        })?
        .clone();
    background(move || operation(catalog)).await
}

async fn background<T: Send + 'static>(
    operation: impl FnOnce() -> Result<T, CoreError> + Send + 'static,
) -> Result<T, CommandError> {
    tauri::async_runtime::spawn_blocking(operation)
        .await
        .map_err(|error| CommandError {
            code: "background_task".into(),
            message: error.to_string(),
        })?
        .map_err(report)
}

fn report(error: CoreError) -> CommandError {
    let error = CommandError::from(error);
    log::error!("{}: {}", error.code, error.message);
    error
}

#[tauri::command(async)]
pub fn set_repository(
    state: State<'_, CatalogState>,
    mod_id: String,
    repository: Option<String>,
) -> Result<Option<String>, CommandError> {
    with_critical_catalog(&state, |catalog| catalog.set_repository(mod_id, repository))
}

#[tauri::command(async)]
pub fn set_mod_source_url(
    state: State<'_, CatalogState>,
    mod_id: String,
    url: Option<String>,
) -> Result<Option<String>, CommandError> {
    with_critical_catalog(&state, |catalog| catalog.set_mod_source_url(mod_id, url))
}

#[tauri::command]
pub async fn check_repository(
    state: State<'_, CatalogState>,
    repository: String,
) -> Result<Option<Release>, CommandError> {
    background_catalog_operation(state, move |catalog| {
        catalog.check_repository(repository, &GitClient::new()?)
    })
    .await
}

#[tauri::command(async)]
pub fn get_update_checks(
    state: State<'_, CatalogState>,
) -> Result<std::collections::HashMap<String, crate::core::github::UpdateCheck>, CommandError> {
    with_catalog(&state, Catalog::update_checks)
}

#[tauri::command(async)]
pub fn get_cached_updates(
    state: State<'_, CatalogState>,
) -> Result<std::collections::HashMap<String, UpdateResult>, CommandError> {
    with_catalog(&state, Catalog::cached_updates)
}

#[tauri::command]
pub async fn check_mod_updates(
    state: State<'_, CatalogState>,
    mod_id: String,
) -> Result<UpdateResult, CommandError> {
    background_catalog_operation(state, move |catalog| {
        catalog.check_mod_updates(mod_id, &GitClient::new()?)
    })
    .await
}

#[tauri::command]
pub async fn list_mod_releases(
    state: State<'_, CatalogState>,
    mod_id: String,
    include_prereleases: bool,
) -> Result<Vec<Release>, CommandError> {
    background_catalog_operation(state, move |catalog| {
        catalog.mod_releases(mod_id, include_prereleases, &GitClient::new()?)
    })
    .await
}

#[tauri::command]
pub async fn download_github(
    state: State<'_, CatalogState>,
    repository: String,
    asset_id: u64,
    filename: String,
) -> Result<String, CommandError> {
    background_catalog_operation(state, move |catalog| {
        catalog.download_github(repository, asset_id, filename, &GitClient::new()?)
    })
    .await
}

#[tauri::command]
pub async fn download_git(
    state: State<'_, CatalogState>,
    repository: String,
    asset_id: u64,
    filename: String,
) -> Result<String, CommandError> {
    download_github(state, repository, asset_id, filename).await
}

#[tauri::command(async)]
pub fn get_dependencies(
    state: State<'_, CatalogState>,
    mod_id: String,
    version: String,
) -> Result<Vec<Dependency>, CommandError> {
    with_catalog(&state, |catalog| catalog.dependencies(mod_id, version))
}

#[tauri::command(async)]
pub fn get_dependency_issues(
    state: State<'_, CatalogState>,
) -> Result<
    std::collections::HashMap<String, Vec<crate::core::dependencies::DependencyWarning>>,
    CommandError,
> {
    with_catalog(&state, |catalog| catalog.dependency_issues())
}

#[tauri::command(async)]
pub fn set_dependencies(
    state: State<'_, CatalogState>,
    mod_id: String,
    version: String,
    dependencies: Vec<Dependency>,
) -> Result<(), CommandError> {
    with_critical_catalog(&state, |catalog| {
        catalog.set_dependencies(mod_id, version, dependencies)
    })
}

#[tauri::command(async)]
pub fn get_exclusions(
    state: State<'_, CatalogState>,
    mod_id: Option<String>,
) -> Result<Exclusions, CommandError> {
    with_catalog(&state, |catalog| catalog.exclusions(mod_id))
}

#[tauri::command(async)]
pub fn set_exclusions(
    state: State<'_, CatalogState>,
    mod_id: Option<String>,
    patterns: Vec<String>,
) -> Result<(), CommandError> {
    with_critical_catalog(&state, |catalog| catalog.set_exclusions(mod_id, patterns))
}
