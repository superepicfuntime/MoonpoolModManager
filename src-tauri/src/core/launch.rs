use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sysinfo::{ProcessesToUpdate, System};
use url::Url;

use super::catalog::Catalog;
use super::error::CoreError;

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameLaunchSettings {
    pub target: Option<String>,
    pub arguments: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameLaunch {
    pub configured_target: Option<String>,
    pub target: Option<String>,
    pub arguments: String,
    pub detected: bool,
    pub available: bool,
    pub running: bool,
    pub launching: bool,
    pub deploying: bool,
    pub critical: bool,
    pub error: Option<String>,
}

const LAUNCHERS: [&str; 3] = [
    "larp-launcher.exe",
    "vodka-launcher.exe",
    "tequila-launcher.exe",
];
const GAMES: [&str; 6] = [
    "gta6.exe",
    "gta vi.exe",
    "gta_vi.exe",
    "vodka.exe",
    "larp.exe",
    "tequila.exe",
];
const LAUNCH_GRACE: Duration = Duration::from_secs(10);

pub(super) struct LaunchCache {
    system: System,
    launcher: Option<(String, Option<PathBuf>, Instant)>,
    started: Option<(String, Instant)>,
}

impl Default for LaunchCache {
    fn default() -> Self {
        Self {
            system: System::new(),
            launcher: None,
            started: None,
        }
    }
}

impl LaunchCache {
    fn launching(&self, target: &str) -> bool {
        self.started.as_ref().is_some_and(|(saved, started)| {
            started.elapsed() < LAUNCH_GRACE
                && if cfg!(windows) {
                    saved.eq_ignore_ascii_case(target)
                } else {
                    saved == target
                }
        })
    }

    fn start(&mut self, target: &str) {
        self.started = Some((target.into(), Instant::now()));
    }

    fn launcher(&mut self, game: &str) -> Option<PathBuf> {
        if let Some((key, value, checked)) = &self.launcher
            && key == game
            && checked.elapsed() < Duration::from_secs(2)
        {
            return value.clone();
        }
        let value = detect_launcher(game);
        self.launcher = Some((game.into(), value.clone(), Instant::now()));
        value
    }
}

impl Catalog {
    pub fn game_launch(&self) -> Result<GameLaunch, CoreError> {
        let connection = self.connect()?;
        let id = super::profiles::active_id(&connection)?;
        let saved = launch_settings(&connection, id)?;
        let game = connection.query_row(
            "SELECT game_path FROM profile_paths WHERE profile_id=(SELECT id FROM active_profile)",
            [],
            |row| row.get::<_, Option<String>>(0),
        )?;
        let (target, detected, error) = match saved.target.as_deref() {
            Some(target) => match validate_target(target) {
                Ok(()) => (Some(target.to_owned()), false, None),
                Err(error) => (Some(target.to_owned()), false, Some(error.to_string())),
            },
            None => match game.as_deref().and_then(|game| {
                self.launch
                    .lock()
                    .unwrap_or_else(|failure| {
                        log::warn!("launch cache was poisoned: {failure}");
                        failure.into_inner()
                    })
                    .launcher(game)
            }) {
                Some(path) => (Some(path.to_string_lossy().into_owned()), true, None),
                None => (None, false, None),
            },
        };
        let (launching, running) = if let Some(target) = target.as_deref() {
            let mut cache = self.launch.lock().unwrap_or_else(|failure| {
                log::warn!("launch cache was poisoned: {failure}");
                failure.into_inner()
            });
            let launching = cache.launching(target);
            (
                launching,
                !launching && game_running_in(&mut cache.system, target),
            )
        } else {
            (false, false)
        };
        Ok(GameLaunch {
            configured_target: saved.target,
            available: target.is_some() && error.is_none(),
            running,
            launching,
            deploying: self.deployment_guard()?.is_none(),
            critical: self.critical_guard()?.is_none(),
            target,
            arguments: saved.arguments,
            detected,
            error,
        })
    }

    pub fn save_game_launch(&self, settings: GameLaunchSettings) -> Result<GameLaunch, CoreError> {
        let critical = self.begin_critical_operation()?;
        let settings = validate_launch_settings(settings)?;
        let value = serde_json::to_string(&settings)
            .map_err(|error| CoreError::Catalog(error.to_string()))?;
        let connection = self.connect()?;
        let key = super::profiles::launch_key(super::profiles::active_id(&connection)?);
        connection.execute("INSERT INTO settings (key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key, value])?;
        drop(critical);
        self.game_launch()
    }

    pub fn launch_game(&self) -> Result<(), CoreError> {
        let launch = self.game_launch()?;
        let _deployment = self.deployment_guard()?.ok_or_else(|| CoreError::InvalidPath {
            field: "game executable",
            message: "mods are currently being deployed; wait for deployment to finish before launching the game".into(),
        })?;
        let _critical = self.critical_guard()?.ok_or_else(|| CoreError::InvalidPath {
            field: "game executable",
            message: "a mod operation is in progress; wait for it to finish before launching the game".into(),
        })?;
        let target = launch.target.ok_or_else(|| CoreError::InvalidPath { field: "game executable", message: "configure a game executable in Settings or select a game folder containing a launcher".into() })?;
        validate_target(&target)?;
        if launch.running {
            return Err(CoreError::InvalidPath {
                field: "game executable",
                message: "the game is already running".into(),
            });
        }
        if launch.launching {
            return Err(CoreError::InvalidPath {
                field: "game executable",
                message: "the game is already launching; wait for it to open".into(),
            });
        }
        let arguments = parse_arguments(&launch.arguments)?;
        if is_steam(&target) {
            #[cfg(target_os = "windows")]
            let mut command = {
                let mut command = Command::new("rundll32.exe");
                command.arg("url.dll,FileProtocolHandler").arg(&target);
                command
            };
            #[cfg(target_os = "macos")]
            let mut command = {
                let mut command = Command::new("open");
                command.arg(&target);
                command
            };
            #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
            let mut command = {
                let mut command = Command::new("xdg-open");
                command.arg(&target);
                command
            };
            detach(&mut command);
            command.spawn().map_err(CoreError::from)?;
        } else {
            let path = Path::new(&target);
            let mut command = Command::new(path);
            if let Some(parent) = path.parent() {
                command.current_dir(parent);
            }
            if arguments.is_empty() && is_known_launcher(path) {
                command.arg("--play");
            } else {
                command.args(arguments);
            }
            detach(&mut command);
            command.spawn().map_err(CoreError::from)?;
        }
        self.launch
            .lock()
            .unwrap_or_else(|failure| {
                log::warn!("launch cache was poisoned: {failure}");
                failure.into_inner()
            })
            .start(&target);

        fn detach(command: &mut Command) {
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const DETACHED_PROCESS: u32 = 0x00000008;
                const CREATE_NEW_PROCESS_GROUP: u32 = 0x00000200;
                command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
            }
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                command.process_group(0);
            }
        }
        Ok(())
    }
}

pub(super) fn launch_settings(
    connection: &rusqlite::Connection,
    id: i64,
) -> Result<GameLaunchSettings, CoreError> {
    let key = super::profiles::launch_key(id);
    let saved: Option<String> = connection
        .query_row("SELECT value FROM settings WHERE key=?1", [&key], |row| {
            row.get(0)
        })
        .optional()?;
    saved
        .map(|value| serde_json::from_str::<GameLaunchSettings>(&value))
        .transpose()
        .map_err(|error| CoreError::Catalog(error.to_string()))
        .map(Option::unwrap_or_default)
}

pub(super) fn validate_launch_settings(
    settings: GameLaunchSettings,
) -> Result<GameLaunchSettings, CoreError> {
    let (target, extra) = settings
        .target
        .as_deref()
        .map(split_target)
        .unwrap_or_default();
    let settings = GameLaunchSettings {
        target,
        arguments: format!("{extra} {}", settings.arguments).trim().to_owned(),
    };
    parse_arguments(&settings.arguments)?;
    if let Some(target) = &settings.target {
        validate_target(target)?;
    }
    if settings.target.as_deref().is_some_and(is_steam) && !settings.arguments.is_empty() {
        return Err(CoreError::InvalidPath {
            field: "game arguments",
            message: "Steam launch URLs do not take separate arguments".into(),
        });
    }
    Ok(settings)
}

pub(super) fn detected_launcher(game: Option<&str>) -> Option<String> {
    game.and_then(detect_launcher)
        .map(|path| path.to_string_lossy().into_owned())
}

fn is_steam(target: &str) -> bool {
    target.starts_with("steam://")
}

fn game_running_in(system: &mut System, target: &str) -> bool {
    system.refresh_processes(ProcessesToUpdate::All, true);
    process_running(system, target)
}

fn process_running(system: &System, target: &str) -> bool {
    let configured = if is_steam(target) {
        None
    } else {
        Some(Path::new(target))
    };
    system
        .processes()
        .values()
        .any(|process| running_process_matches(configured, process.name().to_str(), process.exe()))
}

pub(super) fn runner_for_launcher(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_str()?;
    if name.eq_ignore_ascii_case("larp-launcher.exe") {
        Some("larp.exe")
    } else if name.eq_ignore_ascii_case("vodka-launcher.exe") {
        Some("vodka.exe")
    } else if name.eq_ignore_ascii_case("tequila-launcher.exe") {
        Some("tequila.exe")
    } else {
        None
    }
}

fn running_process_matches(target: Option<&Path>, name: Option<&str>, exe: Option<&Path>) -> bool {
    if let Some(target) = target {
        if let Some(runner) = runner_for_launcher(target) {
            let runner_path = target.with_file_name(runner);
            if exe.is_some_and(|exe| same_executable(exe, &runner_path)) {
                return true;
            }
            return (exe.is_none() || !runner_path.is_file())
                && name.is_some_and(|name| name.eq_ignore_ascii_case(runner));
        }
        return exe.is_some_and(|exe| same_executable(exe, target));
    }
    name.is_some_and(|name| GAMES.iter().any(|known| name.eq_ignore_ascii_case(known)))
}

fn same_executable(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }
    #[cfg(windows)]
    if left
        .to_string_lossy()
        .eq_ignore_ascii_case(&right.to_string_lossy())
    {
        return true;
    }
    std::fs::canonicalize(left)
        .ok()
        .zip(std::fs::canonicalize(right).ok())
        .is_some_and(|(left, right)| left == right)
}

/// Accepts what people paste: quoted paths, as copied by Windows Explorer, and
/// a command line with arguments after the executable.
fn split_target(value: &str) -> (Option<String>, String) {
    let value = value.trim();
    let (path, arguments) = if let Some(rest) = value.strip_prefix('"') {
        rest.split_once('"').unwrap_or((rest, ""))
    } else {
        value
            .to_ascii_lowercase()
            .find(".exe ")
            .filter(|_| !Path::new(value).is_file())
            .map_or((value, ""), |index| value.split_at(index + 4))
    };
    let path = path.trim();
    let path = if is_steam(path) {
        path.to_owned()
    } else {
        // Rebuilding the path gives it the separators of this platform.
        let path = Path::new(path).components().collect::<PathBuf>();
        path.to_string_lossy().into_owned()
    };
    (
        (!path.is_empty()).then_some(path),
        arguments.trim().to_owned(),
    )
}

fn validate_target(target: &str) -> Result<(), CoreError> {
    if is_steam(target) {
        let url = Url::parse(target)
            .map_err(|_| invalid_target("enter a Steam URL such as steam://rungameid/123456"))?;
        if url.scheme() != "steam"
            || url.host_str() != Some("rungameid")
            || url
                .path()
                .strip_prefix('/')
                .is_none_or(|id| id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()))
            || url.query().is_some()
            || url.fragment().is_some()
            || url.username() != ""
            || url.password().is_some()
            || url.port().is_some()
        {
            return Err(invalid_target(
                "enter a Steam URL such as steam://rungameid/123456",
            ));
        }
        return Ok(());
    }
    let path = Path::new(target);
    if !path.is_absolute()
        || path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_none_or(|extension| !extension.eq_ignore_ascii_case("exe"))
    {
        return Err(invalid_target(
            "choose an absolute .exe path or a steam://rungameid/123456 URL",
        ));
    }
    if !path.is_file() {
        return Err(invalid_target(
            "the configured game executable does not exist or is not a file",
        ));
    }
    Ok(())
}

fn invalid_target(message: &str) -> CoreError {
    CoreError::InvalidPath {
        field: "game executable",
        message: message.into(),
    }
}

fn is_known_launcher(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            LAUNCHERS
                .iter()
                .any(|known| name.eq_ignore_ascii_case(known))
        })
}

fn detect_launcher(game: &str) -> Option<PathBuf> {
    let game = Path::new(game);
    for directory in [
        Some(game),
        game.parent(),
        game.parent().and_then(Path::parent),
    ]
    .into_iter()
    .flatten()
    {
        let Ok(entries) = std::fs::read_dir(directory) else {
            continue;
        };
        let entries = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_file())
            .collect::<Vec<_>>();
        for name in LAUNCHERS {
            if let Some(path) = entries.iter().find(|path| {
                path.file_name()
                    .and_then(|value| value.to_str())
                    .is_some_and(|value| value.eq_ignore_ascii_case(name))
            }) {
                return Some(path.clone());
            }
        }
    }
    None
}

fn parse_arguments(value: &str) -> Result<Vec<String>, CoreError> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut active = false;
    let mut chars = value.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '"' => {
                quoted = !quoted;
                active = true;
            }
            '\\' => {
                let mut count = 1;
                while chars.peek() == Some(&'\\') {
                    chars.next();
                    count += 1;
                }
                if chars.peek() == Some(&'"') {
                    current.extend(std::iter::repeat_n('\\', count / 2));
                    if count % 2 == 1 {
                        let closing =
                            quoted && chars.clone().nth(1).is_none_or(|next| next.is_whitespace());
                        if closing {
                            chars.next();
                            current.push('\\');
                            quoted = false;
                        } else {
                            chars.next();
                            current.push('"');
                        }
                    }
                } else {
                    current.extend(std::iter::repeat_n('\\', count));
                }
                active = true;
            }
            character if character.is_whitespace() && !quoted => {
                if active {
                    args.push(std::mem::take(&mut current));
                    active = false;
                }
            }
            _ => {
                current.push(character);
                active = true;
            }
        }
    }
    if quoted {
        return Err(CoreError::InvalidPath {
            field: "game arguments",
            message: "close the quoted game argument".into(),
        });
    }
    if active {
        args.push(current);
    }
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::catalog::catalog_path;

    #[test]
    fn launcher_cache_rechecks_missing_folders_and_reuses_recent_results() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path().join("game");
        std::fs::create_dir(&game).unwrap();
        let game = game.to_str().unwrap();
        let mut cache = LaunchCache::default();
        assert!(cache.launcher(game).is_none());
        std::fs::write(Path::new(game).join("tequila-launcher.exe"), b"fixture").unwrap();
        assert!(cache.launcher(game).is_none());
        cache.launcher.as_mut().unwrap().2 -= Duration::from_secs(3);
        assert!(
            cache
                .launcher(game)
                .unwrap()
                .ends_with("tequila-launcher.exe")
        );
        assert!(
            cache
                .launcher(game)
                .unwrap()
                .ends_with("tequila-launcher.exe")
        );
    }

    #[test]
    fn parses_arguments_and_validates_launch_targets() {
        assert_eq!(
            parse_arguments("--play --profile \"two words\" --flag=\"quoted value\"").unwrap(),
            ["--play", "--profile", "two words", "--flag=quoted value"]
        );
        assert!(parse_arguments("--profile \"unfinished").is_err());
        assert_eq!(
            parse_arguments("\"C:\\Game Folder\\\"").unwrap(),
            ["C:\\Game Folder\\"]
        );
        assert!(validate_target("steam://rungameid/123456").is_ok());
        assert!(validate_target("steam://rungameid/not-a-number").is_err());
        assert!(validate_target("https://example.com/game.exe").is_err());
        assert!(validate_target("game.exe").is_err());
    }

    #[test]
    fn accepts_pasted_paths_and_known_launchers() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("My Games.exe files");
        std::fs::create_dir(&folder).unwrap();
        let launcher = folder.join("Tequila-Launcher.exe");
        std::fs::write(&launcher, []).unwrap();
        let path = launcher.to_str().unwrap();
        let catalog = Catalog::new(catalog_path(&root.path().join("data")));
        let save = |target: String, arguments: &str| {
            let saved = catalog
                .save_game_launch(GameLaunchSettings {
                    target: Some(target),
                    arguments: arguments.into(),
                })
                .unwrap();
            assert!(saved.available);
            assert_eq!(saved.target.as_deref(), Some(path));
            saved.arguments
        };
        assert_eq!(save(format!("\"{path}\""), "--play"), "--play");
        assert_eq!(
            save(format!(" \"{path}\" --play "), "--log"),
            "--play --log"
        );
        assert_eq!(save(path.replace('\\', "/"), ""), "");
        assert_eq!(
            split_target("C:\\Games\\game.exe --play"),
            (Some("C:\\Games\\game.exe".into()), "--play".into())
        );
        assert_eq!(split_target("  "), (None, String::new()));
        assert!(is_known_launcher(&launcher));
        assert_eq!(
            detect_launcher(folder.to_str().unwrap()).as_deref(),
            Some(launcher.as_path())
        );
    }

    #[test]
    fn detects_an_already_running_executable() {
        let executable = std::env::current_exe().unwrap();
        assert!(game_running_in(
            &mut System::new(),
            executable.to_str().unwrap()
        ));
    }

    #[test]
    fn launch_grace_suppresses_detection_for_ten_seconds_and_blocks_duplicate_requests() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(&root.path().join("data")));
        let executable = std::env::current_exe().unwrap();
        let target = executable.to_str().unwrap();
        catalog
            .save_game_launch(GameLaunchSettings {
                target: Some(target.into()),
                arguments: String::new(),
            })
            .unwrap();
        assert!(catalog.game_launch().unwrap().running);
        catalog.launch.lock().unwrap().start(target);
        let status = catalog.game_launch().unwrap();
        assert!(status.launching);
        assert!(!status.running);
        assert!(!catalog.launch.lock().unwrap().launching("different"));
        assert!(
            catalog
                .launch_game()
                .unwrap_err()
                .to_string()
                .contains("already launching")
        );
        catalog.launch.lock().unwrap().started.as_mut().unwrap().1 -= Duration::from_secs(10);
        let status = catalog.game_launch().unwrap();
        assert!(!status.launching);
        assert!(status.running);
    }

    #[test]
    fn known_launchers_only_report_their_corresponding_runner() {
        let root = tempfile::tempdir().unwrap();
        for (launcher, runner) in [
            ("tequila-launcher.exe", "tequila.exe"),
            ("vodka-launcher.exe", "vodka.exe"),
            ("larp-launcher.exe", "larp.exe"),
        ] {
            let launcher = root.path().join(launcher);
            let runner = root.path().join(runner);
            assert!(!running_process_matches(
                Some(&launcher),
                launcher.file_name().unwrap().to_str(),
                Some(&launcher)
            ));
            assert!(running_process_matches(
                Some(&launcher),
                runner.file_name().unwrap().to_str(),
                Some(&runner)
            ));
            assert!(running_process_matches(
                Some(&launcher),
                runner.file_name().unwrap().to_str(),
                None
            ));
            assert!(!running_process_matches(
                Some(&launcher),
                Some("unrelated.exe"),
                None
            ));
        }
        let launcher = root.path().join("tequila-launcher.exe");
        assert!(!running_process_matches(
            Some(&launcher),
            Some("vodka.exe"),
            Some(&root.path().join("vodka.exe"))
        ));
        assert!(!running_process_matches(
            None,
            Some("tequila-launcher.exe"),
            None
        ));
        assert!(running_process_matches(None, Some("gta6.exe"), None));
    }

    #[test]
    fn blocks_launch_during_deployment_until_the_guard_is_released() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(&root.path().join("data")));
        catalog.connect().unwrap();
        assert!(!catalog.game_launch().unwrap().deploying);
        let guard = catalog.begin_deployment().unwrap();
        assert!(catalog.game_launch().unwrap().deploying);
        assert!(catalog.deployment_guard().unwrap().is_none());
        let error = catalog.launch_game().unwrap_err().to_string();
        assert!(error.contains("currently being deployed"), "{error}");
        drop(guard);
        assert!(!catalog.game_launch().unwrap().deploying);
        assert!(catalog.deployment_guard().unwrap().is_some());
    }

    #[test]
    fn critical_operations_share_a_guard_and_block_launch_across_catalog_instances() {
        let root = tempfile::tempdir().unwrap();
        let path = catalog_path(&root.path().join("data"));
        let catalog = Catalog::new(&path);
        let other = Catalog::new(&path);
        catalog.connect().unwrap();
        assert!(!catalog.game_launch().unwrap().critical);
        let first = catalog.begin_critical_operation().unwrap();
        let second = other.begin_critical_operation().unwrap();
        assert!(other.game_launch().unwrap().critical);
        assert!(!other.game_launch().unwrap().deploying);
        assert!(other.critical_guard().unwrap().is_none());
        let error = other.launch_game().unwrap_err().to_string();
        assert!(error.contains("mod operation is in progress"), "{error}");
        drop(first);
        assert!(other.game_launch().unwrap().critical);
        drop(second);
        assert!(!other.game_launch().unwrap().critical);
        assert!(other.critical_guard().unwrap().is_some());
    }

    #[test]
    fn detects_launchers_from_game_folder_parents_and_persists_overrides() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path().join("lmb").join("bin");
        std::fs::create_dir_all(&game).unwrap();
        let launcher = game.parent().unwrap().join("larp-launcher.exe");
        std::fs::write(&launcher, []).unwrap();
        let catalog = Catalog::new(catalog_path(&root.path().join("data")));
        catalog
            .save_settings(super::super::settings::Settings {
                staging_path: None,
                game_path: Some(game.to_string_lossy().into_owned()),
            })
            .unwrap();
        let detected = catalog.game_launch().unwrap();
        assert_eq!(
            detected.target.as_deref(),
            dunce::canonicalize(&launcher).unwrap().to_str()
        );
        assert!(detected.detected && detected.available);
        let saved = catalog
            .save_game_launch(GameLaunchSettings {
                target: Some("steam://rungameid/123456".into()),
                arguments: String::new(),
            })
            .unwrap();
        assert_eq!(saved.target.as_deref(), Some("steam://rungameid/123456"));
        assert!(!saved.detected && saved.available);
        assert!(
            catalog
                .save_game_launch(GameLaunchSettings {
                    target: Some("steam://rungameid/123456".into()),
                    arguments: "--play".into()
                })
                .is_err()
        );
        assert!(
            catalog
                .save_game_launch(GameLaunchSettings::default())
                .unwrap()
                .detected
        );
    }
}
