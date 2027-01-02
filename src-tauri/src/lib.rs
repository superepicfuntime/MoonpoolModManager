mod commands;
mod core;

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use tauri::Manager;

use commands::CatalogState;
use core::catalog::{Catalog, catalog_path};
use core::data_folders::{self, DataFolders};

const IDENTIFIER: &str = "moonpoolmodmanager";
const LEGACY_IDENTIFIER: &str = "app.modmanager.desktop";
const TEMPORARY_LIFETIME: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Moves data from the previous identifier. This has to happen before Tauri
/// starts, because it opens the log and WebView folders. When the move fails,
/// returns the legacy catalog folder to keep using, and the reason.
fn migrate_data_folders(identifier: &str) -> Option<(PathBuf, std::io::Error)> {
    // Test builds use their own identifier and must not take the real data.
    if identifier != IDENTIFIER {
        return None;
    }
    let folders = |name: &str| {
        Some(DataFolders {
            data: dirs::data_dir()?.join(name),
            local: dirs::data_local_dir()?.join(name),
        })
    };
    let legacy = folders(LEGACY_IDENTIFIER)?;
    let current = folders(IDENTIFIER)?;
    let error = data_folders::migrate(&legacy, &current).err()?;
    Some((legacy.data, error))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if core::app_update::helper_requested() {
        if let Err(error) = core::app_update::finish() {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }
    let context = tauri::generate_context!();
    let postponed = migrate_data_folders(&context.config().identifier);
    tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Warn)
                .level_for("modmanager_lib", log::LevelFilter::Info)
                .max_file_size(1024 * 1024)
                .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepOne)
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            let directory = match postponed {
                Some((legacy, error)) => {
                    log::warn!("still using {}: {error}", legacy.display());
                    legacy
                }
                None => app.path().app_data_dir()?,
            };
            let catalog = Catalog::new(catalog_path(&directory));
            let cleanup = catalog.clone();
            let updater = core::app_update::Updater::new(directory.join("updates"));
            if let Err(error) = updater.clean() {
                log::warn!("could not clean updater downloads: {error}");
            }
            app.manage(updater);
            app.manage(CatalogState(Mutex::new(catalog)));
            std::thread::spawn(move || match cleanup.clean_temporary(TEMPORARY_LIFETIME) {
                Ok(0) => {}
                Ok(count) => log::info!("removed {count} abandoned temporary folder(s)"),
                Err(error) => log::warn!("could not clean temporary folders: {error}"),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_settings,
            commands::discover_mods,
            commands::get_profiles,
            commands::save_profile,
            commands::remove_profile,
            commands::switch_profile,
            commands::open_logs,
            commands::classify_import_path,
            commands::get_ownership_conflicts,
            commands::check_app_update,
            commands::download_app_update,
            commands::install_app_update,
            commands::get_app_update_error,
            commands::export_catalog,
            commands::import_catalog,
            commands::github_auth_status,
            commands::github_auth_login,
            commands::github_auth_logout,
            commands::export_configuration,
            commands::import_configuration,
            commands::get_setup_attention,
            commands::get_strategy,
            commands::set_strategy,
            commands::save_settings,
            commands::get_game_launch,
            commands::save_game_launch,
            commands::launch_game,
            commands::inspect_import,
            commands::inspect_loader,
            commands::get_import_decisions,
            commands::stage_import,
            commands::discard_import,
            commands::list_mods,
            commands::open_mod_folder,
            commands::folder_updates,
            commands::edit_mod,
            commands::mod_edit_data,
            commands::save_mod_edit,
            commands::mod_settings,
            commands::preferred_mod_setting,
            commands::set_preferred_mod_setting,
            commands::auto_merge_mod_settings,
            commands::set_auto_merge_mod_settings,
            commands::save_mod_setting,
            commands::reset_mod_setting,
            commands::merge_mod_setting,
            commands::preview_mod_setting_merge,
            commands::mod_setting_backups,
            commands::preview_mod_setting_backup,
            commands::restore_mod_setting_backup,
            commands::rollback_candidates,
            commands::rollback_mods,
            commands::export_mod_list,
            commands::import_mod_list,
            commands::plan_deployment,
            commands::verify_deployments,
            commands::staging_issues,
            commands::reset_staging,
            commands::apply_deployment,
            commands::disable_mod,
            commands::get_history,
            commands::record_error,
            commands::get_errors,
            commands::clear_errors,
            commands::clear_error,
            commands::import_compat,
            commands::compat_folder,
            commands::get_dashboard,
            commands::get_versions,
            commands::cleanup_usage,
            commands::cleanup_old_versions,
            commands::remove_version,
            commands::remove_mod,
            commands::set_repository,
            commands::set_mod_source_url,
            commands::check_repository,
            commands::get_cached_updates,
            commands::get_update_checks,
            commands::check_mod_updates,
            commands::list_mod_releases,
            commands::download_github,
            commands::download_git,
            commands::get_dependencies,
            commands::get_dependency_issues,
            commands::set_dependencies,
            commands::get_exclusions,
            commands::set_exclusions
        ])
        .build(context)
        .expect("error while building tauri application")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::Ready)
                && let Err(error) = app.state::<core::app_update::Updater>().confirm_launch()
            {
                log::warn!("could not confirm Moonpool update launch: {error}");
            }
        });
}
