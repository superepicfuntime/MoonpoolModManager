use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::error::CoreError;
use super::github::{GithubClient, ReleaseAsset};

pub const REPOSITORY: &str = "superepicfuntime/MoonpoolModManager";
const HELPER: &str = "--moonpool-finish-update";
const READY: &str = "--moonpool-update-ready";
const STABLE_EXECUTABLE: &str = "Moonpool.exe";
const MAX_CHECKSUMS: u64 = 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdate {
    pub version: String,
    pub url: String,
    pub asset: ReleaseAsset,
    pub checksums: ReleaseAsset,
}

pub struct Updater {
    pub directory: PathBuf,
    pub prepared: Mutex<Option<Prepared>>,
}

pub struct Prepared {
    version: String,
    path: PathBuf,
    hash: String,
}

fn error(message: impl std::fmt::Display) -> CoreError {
    CoreError::Update(message.to_string())
}

impl Updater {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            prepared: Mutex::new(None),
        }
    }

    pub fn check(&self, client: &GithubClient) -> Result<Option<AppUpdate>, CoreError> {
        let Some(release) = client.latest(REPOSITORY)? else {
            return Ok(None);
        };
        let version = Version::parse(release.tag.trim_start_matches(['v', 'V'])).map_err(error)?;
        let current = Version::parse(env!("CARGO_PKG_VERSION")).map_err(error)?;
        if version <= current || !version.pre.is_empty() || !version.build.is_empty() {
            return Ok(None);
        }
        let asset = release
            .assets
            .iter()
            .find(|asset| {
                asset.name == STABLE_EXECUTABLE && asset.size > 0 && asset.size <= 256 * 1024 * 1024
            })
            .or_else(|| {
                release.assets.iter().find(|asset| {
                    asset.name == legacy_executable(&version)
                        && asset.size > 0
                        && asset.size <= 256 * 1024 * 1024
                })
            })
            .ok_or_else(|| {
                error("the release does not contain a supported Windows x64 portable executable")
            })?;
        let checksums = release
            .assets
            .iter()
            .find(|asset| {
                asset.name == "SHA256SUMS.txt" && asset.size > 0 && asset.size <= MAX_CHECKSUMS
            })
            .ok_or_else(|| error("the release does not contain SHA256SUMS.txt"))?;
        Ok(Some(AppUpdate {
            version: version.to_string(),
            url: release.url,
            asset: asset.clone(),
            checksums: checksums.clone(),
        }))
    }

    pub fn prepare(&self, client: &GithubClient, update: AppUpdate) -> Result<(), CoreError> {
        let version = Version::parse(&update.version).map_err(error)?;
        let current = Version::parse(env!("CARGO_PKG_VERSION")).map_err(error)?;
        if version <= current
            || !version.pre.is_empty()
            || !version.build.is_empty()
            || (update.asset.name != STABLE_EXECUTABLE
                && update.asset.name != legacy_executable(&version))
            || update.checksums.name != "SHA256SUMS.txt"
            || update.asset.size == 0
            || update.asset.size > 256 * 1024 * 1024
            || update.checksums.size == 0
            || update.checksums.size > MAX_CHECKSUMS
        {
            return Err(error("invalid Moonpool update assets or version"));
        }
        let directory = self.directory.join(Uuid::new_v4().to_string());
        fs::create_dir_all(&directory)?;
        let result = (|| {
            let sums = client.download_app_asset(
                REPOSITORY,
                update.checksums.id,
                &update.checksums.name,
                &directory,
            )?;
            if fs::metadata(&sums)?.len() != update.checksums.size {
                return Err(error("the checksum download size did not match"));
            }
            let checksum = checksum(&fs::read_to_string(sums)?, &update.asset.name)?;
            let path = client.download_app_asset(
                REPOSITORY,
                update.asset.id,
                &update.asset.name,
                &directory,
            )?;
            if fs::metadata(&path)?.len() != update.asset.size {
                return Err(error("the executable download size did not match"));
            }
            if hash(&path)? != checksum {
                return Err(error(
                    "the executable SHA-256 did not match the release checksum",
                ));
            }
            Ok(Prepared {
                version: version.to_string(),
                path,
                hash: checksum,
            })
        })();
        match result {
            Ok(prepared) => {
                let mut state = self
                    .prepared
                    .lock()
                    .map_err(|_| error("the updater is unavailable"))?;
                if let Some(previous) = state.take() {
                    remove_download(&previous.path);
                }
                *state = Some(prepared);
                Ok(())
            }
            Err(error) => {
                let _ = fs::remove_dir_all(&directory);
                Err(error)
            }
        }
    }

    pub fn install(&self, version: &str) -> Result<(), CoreError> {
        if cfg!(debug_assertions) {
            return Err(error(
                "updates can only be installed from a portable release; download it from GitHub instead",
            ));
        }
        let state = self
            .prepared
            .lock()
            .map_err(|_| error("the updater is unavailable"))?;
        let prepared = state
            .as_ref()
            .ok_or_else(|| error("download the update first"))?;
        if prepared.version != version || hash(&prepared.path)? != prepared.hash {
            return Err(error("the downloaded update changed; download it again"));
        }
        let current = std::env::current_exe()?;
        let parent = current
            .parent()
            .ok_or_else(|| error("the application folder is unavailable"))?;
        let backup = parent.join(format!(".moonpool-backup-{}.exe", Uuid::new_v4()));
        let staged = parent.join(format!(".moonpool-update-{}.exe", Uuid::new_v4()));
        let ready = self
            .directory
            .join(format!("launch-{}.ready", Uuid::new_v4()));
        let mut target = File::create_new(&staged)?;
        let mut source = File::open(&prepared.path)?;
        if let Err(error) = std::io::copy(&mut source, &mut target) {
            drop(target);
            let _ = fs::remove_file(&staged);
            return Err(error.into());
        }
        drop(target);
        if hash(&staged)? != prepared.hash {
            let _ = fs::remove_file(&staged);
            return Err(error("the staged update could not be copied correctly"));
        }
        let helper = self
            .directory
            .join(Uuid::new_v4().to_string())
            .join("helper.exe");
        fs::create_dir_all(
            helper
                .parent()
                .ok_or_else(|| error("the updater folder is unavailable"))?,
        )?;
        if let Err(error) = fs::copy(&current, &helper) {
            let _ = fs::remove_dir_all(helper.parent().unwrap());
            let _ = fs::remove_file(&staged);
            return Err(error.into());
        }
        let failure = self.directory.join("last-error.txt");
        let _ = fs::remove_file(&failure);
        fs::write(&ready, format!("pending\n{}", backup.display()))?;
        let mut command = Command::new(&helper);
        command
            .arg(HELPER)
            .arg(&current)
            .arg(&staged)
            .arg(&backup)
            .arg(&failure)
            .arg(&ready)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x00000008 | 0x08000000);
        }
        if let Err(error) = command.spawn() {
            let _ = fs::remove_dir_all(helper.parent().unwrap());
            let _ = fs::remove_file(&staged);
            let _ = fs::remove_file(&ready);
            return Err(error.into());
        }
        Ok(())
    }

    pub fn take_error(&self) -> Result<Option<String>, CoreError> {
        let path = self.directory.join("last-error.txt");
        match fs::read_to_string(&path) {
            Ok(value) => {
                fs::remove_file(path)?;
                Ok(Some(value))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub fn store(&self, prepared: Prepared) -> Result<(), CoreError> {
        let mut state = self
            .prepared
            .lock()
            .map_err(|_| error("the updater is unavailable"))?;
        if let Some(previous) = state.take() {
            remove_download(&previous.path);
        }
        *state = Some(prepared);
        Ok(())
    }

    pub fn clean(&self) -> Result<(), CoreError> {
        let entries = match fs::read_dir(&self.directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        for entry in entries {
            let entry = entry?;
            if entry.file_type()?.is_dir()
                && let Some(name) = entry.file_name().to_str()
                && Uuid::parse_str(name).is_ok()
            {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        Ok(())
    }

    pub fn confirm_launch(&self) -> Result<(), CoreError> {
        let Some(path) = std::env::args_os()
            .skip(1)
            .collect::<Vec<_>>()
            .windows(2)
            .find_map(|args| (args[0] == READY).then(|| PathBuf::from(&args[1])))
        else {
            if let Ok(current) = std::env::current_exe() {
                cleanup_confirmed_backups(&self.directory, &current)?;
            }
            return Ok(());
        };
        if !valid_marker(&self.directory, &path) {
            return Err(error("invalid Moonpool update confirmation path"));
        }
        let pending = fs::read_to_string(&path)?;
        let backup = pending
            .strip_prefix("pending\n")
            .ok_or_else(|| error("the Moonpool update confirmation was not pending"))?;
        fs::write(
            path,
            format!("ready\n{backup}\n{}", env!("CARGO_PKG_VERSION")),
        )?;
        Ok(())
    }
}

fn legacy_executable(version: &Version) -> String {
    format!("Moonpool_{version}_x64-portable.exe")
}

fn valid_marker(directory: &Path, path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let id = name
        .strip_prefix("launch-")
        .and_then(|name| name.strip_suffix(".ready"));
    path.parent() == Some(directory) && id.is_some_and(|id| Uuid::parse_str(id).is_ok())
}

fn cleanup_confirmed_backups(directory: &Path, current: &Path) -> Result<(), CoreError> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        let path = entry?.path();
        if !valid_marker(directory, &path) {
            continue;
        }
        let content = fs::read_to_string(&path)?;
        let Some(backup) = content
            .strip_prefix("ready\n")
            .and_then(|value| value.lines().next())
        else {
            continue;
        };
        let backup = Path::new(backup);
        let name = backup
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        let id = name
            .strip_prefix(".moonpool-backup-")
            .and_then(|name| name.strip_suffix(".exe"));
        if backup.parent() != current.parent() || id.is_none_or(|id| Uuid::parse_str(id).is_err()) {
            continue;
        }
        if fs::symlink_metadata(backup).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
            continue;
        }
        remove_backup(backup)?;
        fs::remove_file(path)?;
    }
    Ok(())
}

fn remove_download(path: &Path) {
    if let Some(directory) = path.parent().and_then(Path::parent) {
        let _ = fs::remove_dir_all(directory);
    }
}

fn hash(path: &Path) -> Result<String, CoreError> {
    let mut input = File::open(path)?;
    let mut buffer = [0; 64 * 1024];
    let mut digest = Sha256::new();
    loop {
        let size = input.read(&mut buffer)?;
        if size == 0 {
            break;
        }
        digest.update(&buffer[..size]);
    }
    Ok(digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn checksum(contents: &str, name: &str) -> Result<String, CoreError> {
    for line in contents.lines() {
        let Some((hash, filename)) = line.split_once("  ").or_else(|| line.split_once('*')) else {
            continue;
        };
        if filename.trim() != name {
            continue;
        }
        if hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Ok(hash.to_ascii_lowercase());
        }
    }
    Err(error(
        "the release checksum does not contain a valid hash for the executable",
    ))
}

pub fn helper_requested() -> bool {
    std::env::args_os().nth(1).is_some_and(|arg| arg == HELPER)
}

pub fn finish() -> Result<(), CoreError> {
    let arguments: Vec<_> = std::env::args_os().skip(2).collect();
    if arguments.len() != 5 {
        return Err(error("invalid update helper arguments"));
    }
    let current = PathBuf::from(&arguments[0]);
    let staged = PathBuf::from(&arguments[1]);
    let backup = PathBuf::from(&arguments[2]);
    let failure = PathBuf::from(&arguments[3]);
    let ready = PathBuf::from(&arguments[4]);
    finish_update(
        &current,
        &staged,
        &backup,
        (&failure, &ready),
        |current, ready| {
            let mut command = Command::new(current);
            command.arg(READY).arg(ready);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                command.creation_flags(0x00000008);
            }
            command.spawn().map_err(CoreError::from)
        },
        |child| {
            child
                .try_wait()
                .map(|status| status.is_none())
                .map_err(CoreError::from)
        },
        |child| {
            let _ = child.kill();
        },
    )
}

fn finish_update<T>(
    current: &Path,
    staged: &Path,
    backup: &Path,
    state: (&Path, &Path),
    launch: impl FnOnce(&Path, &Path) -> Result<T, CoreError>,
    mut running: impl FnMut(&mut T) -> Result<bool, CoreError>,
    abort: impl FnOnce(&mut T),
) -> Result<(), CoreError> {
    let (failure, ready) = state;
    if let Err(error) = replace(current, staged, backup) {
        if let Ok(mut file) = File::create(failure) {
            let _ = writeln!(
                file,
                "Moonpool could not replace the portable app: {error}. {} Close other running copies and retry, or download the release manually.",
                if backup.exists() {
                    format!("The previous version is at {}.", backup.display())
                } else {
                    "The previous version was kept.".into()
                }
            );
        }
        if !backup.exists() {
            let _ = fs::remove_file(staged);
        }
        let _ = Command::new(current).spawn();
        return Err(error);
    }
    let result = (|| {
        let mut child = launch(current, ready)?;
        let started = Instant::now();
        loop {
            if fs::read_to_string(ready).is_ok_and(|content| content.starts_with("ready\n")) {
                break;
            }
            if !running(&mut child)? {
                return Err(error("the updated application exited before it was ready"));
            }
            if started.elapsed() >= Duration::from_secs(30) {
                abort(&mut child);
                return Err(error("the updated application did not become ready"));
            }
            thread::sleep(Duration::from_millis(200));
        }
        Ok(())
    })();
    if let Err(error) = result {
        if let Err(rollback) =
            fs::rename(current, staged).and_then(|()| fs::rename(backup, current))
        {
            return Err(error_message(format!(
                "{error}; could not restore the previous version: {rollback}"
            )));
        }
        let _ = fs::write(
            failure,
            format!("Moonpool restored the previous version: {error}"),
        );
        let _ = fs::remove_file(ready);
        let _ = Command::new(current).spawn();
        return Err(error);
    }
    if let Err(error) = remove_backup(backup) {
        let _ = fs::write(
            failure,
            format!(
                "Moonpool launched, but could not remove the previous executable at {}: {error}",
                backup.display()
            ),
        );
        return Err(error);
    }
    let _ = fs::remove_file(staged);
    let _ = fs::remove_file(ready);
    Ok(())
}

fn remove_backup(backup: &Path) -> Result<(), CoreError> {
    let started = Instant::now();
    loop {
        match fs::remove_file(backup) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) if started.elapsed() < Duration::from_secs(5) => {
                thread::sleep(Duration::from_millis(200))
            }
            Err(error) => return Err(error.into()),
        }
    }
}

fn error_message(value: String) -> CoreError {
    error(value)
}

fn replace(current: &Path, staged: &Path, backup: &Path) -> Result<(), CoreError> {
    let started = Instant::now();
    loop {
        match fs::rename(current, backup) {
            Ok(()) => break,
            Err(error) if started.elapsed() < Duration::from_secs(15) => {
                thread::sleep(Duration::from_millis(200));
                if started.elapsed() >= Duration::from_secs(15) {
                    return Err(error.into());
                }
            }
            Err(error) => return Err(error.into()),
        }
    }
    if let Err(error) = fs::rename(staged, current) {
        if let Err(rollback) = fs::rename(backup, current) {
            return Err(error_message(format!(
                "{error}; could not restore the previous version: {rollback}"
            )));
        }
        return Err(error.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_are_exact_and_hashes_match() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("app.exe");
        fs::write(&path, b"portable").unwrap();
        let hash = hash(&path).unwrap();
        assert_eq!(
            checksum(&format!("{hash}  app.exe\n"), "app.exe").unwrap(),
            hash
        );
        assert!(checksum(&format!("{hash}  different.exe"), "app.exe").is_err());
        assert!(checksum("invalid  app.exe", "app.exe").is_err());
    }

    #[test]
    fn replacement_rolls_back_if_staged_file_cannot_be_moved() {
        let directory = tempfile::tempdir().unwrap();
        let current = directory.path().join("current.exe");
        let backup = directory.path().join("backup.exe");
        fs::write(&current, b"old").unwrap();
        assert!(replace(&current, &directory.path().join("missing"), &backup).is_err());
        assert_eq!(fs::read(&current).unwrap(), b"old");
        assert!(!backup.exists());
        let staged = directory.path().join("new.exe");
        fs::write(&staged, b"new").unwrap();
        replace(&current, &staged, &backup).unwrap();
        assert_eq!(fs::read(&current).unwrap(), b"new");
        assert_eq!(fs::read(&backup).unwrap(), b"old");
    }

    #[test]
    fn removes_backup_only_after_the_replacement_confirms_launch() {
        let directory = tempfile::tempdir().unwrap();
        let current = directory.path().join("Moonpool.exe");
        let staged = directory.path().join("staged.exe");
        let backup = directory
            .path()
            .join(format!(".moonpool-backup-{}.exe", Uuid::new_v4()));
        let failure = directory.path().join("failure.txt");
        let ready = directory.path().join("launch.ready");
        fs::write(&current, b"old").unwrap();
        fs::write(&staged, b"new").unwrap();
        let mut checked = 0;
        finish_update(
            &current,
            &staged,
            &backup,
            (&failure, &ready),
            |_, ready| {
                assert_eq!(fs::read(&backup).unwrap(), b"old");
                fs::write(ready, "pending").unwrap();
                Ok(())
            },
            |_| {
                checked += 1;
                if checked == 2 {
                    fs::write(&ready, "ready\nbackup").unwrap();
                }
                Ok(true)
            },
            |_| {},
        )
        .unwrap();
        assert_eq!(checked, 2);
        assert_eq!(fs::read(&current).unwrap(), b"new");
        assert!(!backup.exists());
        assert!(!ready.exists());
    }

    #[test]
    fn restores_the_previous_executable_when_the_replacement_exits_before_ready() {
        let directory = tempfile::tempdir().unwrap();
        let current = directory.path().join("Moonpool.exe");
        let staged = directory.path().join("staged.exe");
        let backup = directory.path().join("backup.exe");
        let failure = directory.path().join("failure.txt");
        let ready = directory.path().join("launch.ready");
        fs::write(&current, b"old").unwrap();
        fs::write(&staged, b"new").unwrap();
        let error = finish_update(
            &current,
            &staged,
            &backup,
            (&failure, &ready),
            |_, _| Ok(()),
            |_| Ok(false),
            |_| {},
        )
        .unwrap_err();
        assert!(error.to_string().contains("exited before it was ready"));
        assert_eq!(fs::read(&current).unwrap(), b"old");
        assert_eq!(fs::read(&staged).unwrap(), b"new");
        assert!(!backup.exists());
        assert!(fs::read_to_string(failure).unwrap().contains("restored"));
    }

    #[test]
    fn cleans_only_confirmed_backups_beside_the_current_executable() {
        let directory = tempfile::tempdir().unwrap();
        let updates = directory.path().join("updates");
        fs::create_dir(&updates).unwrap();
        let current = directory.path().join("Moonpool.exe");
        let backup = directory
            .path()
            .join(format!(".moonpool-backup-{}.exe", Uuid::new_v4()));
        let unrelated = directory
            .path()
            .join(format!(".moonpool-backup-{}.exe", Uuid::new_v4()));
        fs::write(&backup, b"old").unwrap();
        fs::write(&unrelated, b"unrelated").unwrap();
        let ready = updates.join(format!("launch-{}.ready", Uuid::new_v4()));
        fs::write(&ready, format!("ready\n{}", backup.display())).unwrap();
        cleanup_confirmed_backups(&updates, &current).unwrap();
        assert!(!backup.exists());
        assert!(!ready.exists());
        assert!(unrelated.exists());
    }

    #[test]
    fn checks_release_assets_and_rejects_a_bad_download_hash() {
        let directory = tempfile::tempdir().unwrap();
        let updater = Updater::new(directory.path().join("updates"));
        let mut server = mockito::Server::new();
        let version = "99.0.0";
        let filename = STABLE_EXECUTABLE;
        let sums = format!("{}  {filename}", "0".repeat(64));
        let release = serde_json::json!({
            "tag_name": format!("v{version}"), "name": "Moonpool", "html_url": "https://github.com/superepicfuntime/MoonpoolModManager/releases/tag/v99.0.0", "prerelease": false,
            "assets": [
                {"id": 1, "name": filename, "browser_download_url": "https://github.com/superepicfuntime/MoonpoolModManager/releases/download/v99.0.0/app.exe", "size": 3},
                {"id": 2, "name": "SHA256SUMS.txt", "browser_download_url": "https://github.com/superepicfuntime/MoonpoolModManager/releases/download/v99.0.0/SHA256SUMS.txt", "size": sums.len()}
            ]
        });
        let endpoint = "/repos/superepicfuntime/MoonpoolModManager/releases";
        let latest = server
            .mock("GET", format!("{endpoint}/latest").as_str())
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(release.to_string())
            .create();
        let sums_mock = server
            .mock("GET", format!("{endpoint}/assets/2").as_str())
            .with_status(200)
            .with_body(&sums)
            .create();
        let executable = server
            .mock("GET", format!("{endpoint}/assets/1").as_str())
            .with_status(200)
            .with_body("bad")
            .create();
        let client = GithubClient::with_base(&format!("{}/", server.url()), None).unwrap();
        let update = updater.check(&client).unwrap().unwrap();
        assert_eq!(update.version, version);
        assert_eq!(update.asset.name, filename);
        assert!(
            updater
                .prepare(&client, update.clone())
                .unwrap_err()
                .to_string()
                .contains("SHA-256")
        );
        assert!(updater.prepared.lock().unwrap().is_none());
        latest.assert();
        sums_mock.assert();
        executable.assert();
        let mut server = mockito::Server::new();
        let hash: String = Sha256::digest(b"bad")
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let sums = format!("{hash}  {filename}");
        let sums_mock = server
            .mock("GET", format!("{endpoint}/assets/2").as_str())
            .with_status(200)
            .with_body(&sums)
            .create();
        let executable = server
            .mock("GET", format!("{endpoint}/assets/1").as_str())
            .with_status(200)
            .with_body("bad")
            .create();
        let client = GithubClient::with_base(&format!("{}/", server.url()), None).unwrap();
        updater.prepare(&client, update).unwrap();
        assert!(updater.prepared.lock().unwrap().is_some());
        sums_mock.assert();
        executable.assert();
    }

    #[test]
    fn prefers_the_stable_executable_and_accepts_legacy_releases() {
        let directory = tempfile::tempdir().unwrap();
        let updater = Updater::new(directory.path().join("updates"));
        let mut server = mockito::Server::new();
        let version = "99.0.0";
        let legacy = legacy_executable(&Version::parse(version).unwrap());
        let release = serde_json::json!({
            "tag_name": format!("v{version}"), "name": "Moonpool", "html_url": "https://github.com/superepicfuntime/MoonpoolModManager/releases", "prerelease": false,
            "assets": [
                {"id": 1, "name": legacy, "browser_download_url": "https://github.com/owner/repo/legacy.exe", "size": 3},
                {"id": 2, "name": STABLE_EXECUTABLE, "browser_download_url": "https://github.com/owner/repo/Moonpool.exe", "size": 3},
                {"id": 3, "name": "SHA256SUMS.txt", "browser_download_url": "https://github.com/owner/repo/SHA256SUMS.txt", "size": 3}
            ]
        });
        let endpoint = "/repos/superepicfuntime/MoonpoolModManager/releases/latest";
        let latest = server
            .mock("GET", endpoint)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(release.to_string())
            .create();
        let client = GithubClient::with_base(&format!("{}/", server.url()), None).unwrap();
        assert_eq!(
            updater.check(&client).unwrap().unwrap().asset.name,
            STABLE_EXECUTABLE
        );
        latest.assert();
        let mut legacy_release = release;
        legacy_release["assets"].as_array_mut().unwrap().remove(1);
        let latest = server
            .mock("GET", endpoint)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(legacy_release.to_string())
            .create();
        assert_eq!(updater.check(&client).unwrap().unwrap().asset.name, legacy);
        latest.assert();
    }
}
