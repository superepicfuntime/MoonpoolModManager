use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rusqlite::{Connection, TransactionBehavior};

use super::error::CoreError;

const SCHEMA: &str = include_str!("schema.sql");
const OPTIONAL_METADATA_DESTINATION: &str =
    include_str!("migrations/002_optional_metadata_destination.sql");
const BACKUP_HISTORY: &str = include_str!("migrations/003_backup_history.sql");
const HISTORY_RETENTION: &str = include_str!("migrations/004_history_retention.sql");
const GITHUB_SOURCES: &str = include_str!("migrations/005_github_sources.sql");
const DEPENDENCIES: &str = include_str!("migrations/006_dependencies.sql");
const EXCLUSIONS: &str = include_str!("migrations/007_exclusions.sql");
const EXPLICIT_DESTINATIONS: &str = include_str!("migrations/008_explicit_destinations.sql");
const EXCLUSION_OVERRIDES: &str = include_str!("migrations/009_exclusion_overrides.sql");
const UPDATE_CACHE: &str = include_str!("migrations/010_update_cache.sql");
const REMOVE_AUTO_UPDATES: &str = include_str!("migrations/011_remove_auto_updates.sql");
const EXPLICIT_EXCLUSIONS: &str = include_str!("migrations/012_explicit_exclusions.sql");
const MOD_SOURCE_URL: &str = include_str!("migrations/013_mod_source_url.sql");
const MOD_LOADER: &str = include_str!("migrations/014_mod_loader.sql");
const JOURNAL_PROGRESS: &str = include_str!("migrations/015_journal_progress.sql");
const UPDATE_CHECKS: &str = include_str!("migrations/016_update_checks.sql");
const CONFIG_OVERRIDES: &str = include_str!("migrations/017_config_overrides.sql");
const ERROR_HISTORY: &str = include_str!("migrations/018_error_history.sql");
const ERROR_SEVERITY: &str = include_str!("migrations/019_error_severity.sql");
const DEDUPLICATE_UPDATE_ERRORS: &str =
    include_str!("migrations/020_deduplicate_update_errors.sql");
const OWNERSHIP_PRIORITY: &str = include_str!("migrations/021_ownership_priority.sql");
const COMBINE_REPEAT_ERRORS: &str = include_str!("migrations/022_combine_repeat_errors.sql");
const REPAIR_OWNERSHIP_PRIORITY: &str =
    include_str!("migrations/023_repair_ownership_priority.sql");
const OWNERSHIP_SKIP: &str = include_str!("migrations/024_ownership_skip.sql");
const DEPLOYMENT_PROFILES: &str = include_str!("migrations/025_deployment_profiles.sql");
const OPTIONAL_DEPENDENCIES: &str = include_str!("migrations/026_optional_dependencies.sql");
const HISTORY_INDEXES: &str = include_str!("migrations/027_history_indexes.sql");
const SCHEMA_VERSION: i64 = 27;
static MAINTENANCE: Mutex<()> = Mutex::new(());

#[derive(Clone)]
pub struct Catalog {
    path: PathBuf,
    pub(super) recovery: Arc<Mutex<super::staging_recovery::RecoveryCache>>,
    pub(super) launch: Arc<Mutex<super::launch::LaunchCache>>,
    layout: Arc<Mutex<Option<Option<String>>>>,
    pub(crate) discovery: Arc<Mutex<super::discovery::DiscoveryCache>>,
}

impl Catalog {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            recovery: Arc::new(Mutex::new(super::staging_recovery::RecoveryCache::default())),
            launch: Arc::new(Mutex::new(super::launch::LaunchCache::default())),
            layout: Arc::new(Mutex::new(None)),
            discovery: Arc::new(Mutex::new(super::discovery::DiscoveryCache::default())),
        }
    }

    pub(super) fn compat_directory(&self) -> Option<PathBuf> {
        self.path.parent().map(|path| path.join("compat"))
    }

    pub fn connect(&self) -> Result<Connection, CoreError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut connection = Connection::open(&self.path)?;
        connection.busy_timeout(std::time::Duration::from_secs(5))?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "FULL")?;
        self.migrate(&mut connection)?;
        let has_paths: bool = connection.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='profile_paths')", [], |row| row.get(0))?;
        let staging: Option<String> = if has_paths {
            connection.query_row("SELECT staging_path FROM profile_paths WHERE profile_id=(SELECT id FROM active_profile)", [], |row| row.get(0))?
        } else {
            None
        };
        {
            let mut layout = self
                .layout
                .lock()
                .map_err(|_| CoreError::Catalog("catalog layout cache is unavailable".into()))?;
            if layout.as_ref() != Some(&staging)
                || staging
                    .as_deref()
                    .is_some_and(|path| std::path::Path::new(path).join("mods").exists())
                || (has_paths && connection.query_row("SELECT EXISTS(SELECT 1 FROM mod_versions WHERE payload_path LIKE 'mods/%' OR payload_path NOT LIKE (mod_id || '/%'))", [], |row| row.get::<_, bool>(0))?)
            {
                let _maintenance = MAINTENANCE
                    .lock()
                    .map_err(|_| CoreError::Catalog("catalog maintenance is unavailable".into()))?;
                super::staging_layout::migrate(&connection)?;
                *layout = Some(staging);
            }
        }
        self.recover_pending(&connection)?;
        Ok(connection)
    }

    /// Holds an OS file lock for the whole operation, so that connections opened
    /// by other threads or processes do not mistake its journal for a crash.
    pub(super) fn begin_operation(&self) -> Result<File, CoreError> {
        let connection = self.connect()?;
        let lock = self.operation_lock()?;
        lock.lock()?;
        super::deployment::recover(&connection)?;
        Ok(lock)
    }

    fn operation_lock(&self) -> Result<File, CoreError> {
        let mut path = self.path.clone().into_os_string();
        path.push(".lock");
        Ok(File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)?)
    }

    pub(super) fn deployment_guard(&self) -> Result<Option<File>, CoreError> {
        let mut path = self.path.clone().into_os_string();
        path.push(".deployment.lock");
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(lock)),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }

    pub(super) fn critical_guard(&self) -> Result<Option<File>, CoreError> {
        let lock = self.critical_lock()?;
        // Status probes briefly take the same lock; retry to avoid false positives.
        for attempt in 0..3 {
            match lock.try_lock() {
                Ok(()) => return Ok(Some(lock)),
                Err(TryLockError::WouldBlock) if attempt < 2 => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(TryLockError::WouldBlock) => return Ok(None),
                Err(TryLockError::Error(error)) => return Err(error.into()),
            }
        }
        Ok(None)
    }

    pub fn begin_critical_operation(&self) -> Result<File, CoreError> {
        let lock = self.critical_lock()?;
        lock.lock_shared()?;
        Ok(lock)
    }

    fn critical_lock(&self) -> Result<File, CoreError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut path = self.path.clone().into_os_string();
        path.push(".critical.lock");
        Ok(File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)?)
    }

    pub(super) fn begin_deployment(&self) -> Result<File, CoreError> {
        let lock = self.deployment_guard()?;
        if let Some(lock) = lock {
            return Ok(lock);
        }

        let mut path = self.path.clone().into_os_string();
        path.push(".deployment.lock");
        let lock = File::options().write(true).open(path)?;
        lock.lock()?;
        Ok(lock)
    }

    pub(super) fn begin_mod_deployment(&self, mod_id: &str) -> Result<File, CoreError> {
        super::paths::id(mod_id)?;
        let mut path = self.path.clone().into_os_string();
        path.push(format!(".deployment-{}.lock", mod_id.to_ascii_lowercase()));
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)?;
        match lock.try_lock() {
            Ok(()) => Ok(lock),
            Err(TryLockError::WouldBlock) => Err(CoreError::Deployment(format!(
                "{mod_id} is already being deployed; wait for the current deployment to finish"
            ))),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }

    fn recover_pending(&self, connection: &Connection) -> Result<(), CoreError> {
        if !super::deployment::has_pending(connection)? {
            return Ok(());
        }
        let lock = self.operation_lock()?;
        match lock.try_lock() {
            Ok(()) => super::deployment::recover(connection),
            Err(TryLockError::WouldBlock) => Ok(()),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }

    fn migrate(&self, connection: &mut Connection) -> Result<(), CoreError> {
        let current: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if current == SCHEMA_VERSION {
            return Ok(());
        }
        if current > 0 && current < SCHEMA_VERSION {
            self.backup_before_migration(current)?;
        }
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = transaction.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(CoreError::Catalog(format!(
                "database version {version} is newer than this application supports"
            )));
        }
        if version == 0 {
            transaction.execute_batch(SCHEMA)?;
            transaction.pragma_update(None, "user_version", 1)?;
        }
        if version < 2 {
            transaction.execute_batch(OPTIONAL_METADATA_DESTINATION)?;
            transaction.pragma_update(None, "user_version", 2)?;
        }
        if version < 3 {
            transaction.execute_batch(BACKUP_HISTORY)?;
            transaction.pragma_update(None, "user_version", 3)?;
        }
        if version < 4 {
            transaction.execute_batch(HISTORY_RETENTION)?;
            transaction.pragma_update(None, "user_version", 4)?;
        }
        if version < 5 {
            transaction.execute_batch(GITHUB_SOURCES)?;
            transaction.pragma_update(None, "user_version", 5)?;
        }
        if version < 6 {
            transaction.execute_batch(DEPENDENCIES)?;
            transaction.pragma_update(None, "user_version", 6)?;
        }
        if version < 7 {
            transaction.execute_batch(EXCLUSIONS)?;
            transaction.pragma_update(None, "user_version", 7)?;
        }
        if version < 8 {
            transaction.execute_batch(EXPLICIT_DESTINATIONS)?;
            transaction.pragma_update(None, "user_version", 8)?;
        }
        if version < 9 {
            transaction.execute_batch(EXCLUSION_OVERRIDES)?;
            transaction.pragma_update(None, "user_version", 9)?;
        }
        if version < 10 {
            transaction.execute_batch(UPDATE_CACHE)?;
            transaction.pragma_update(None, "user_version", 10)?;
        }
        if version < 11 {
            transaction.execute_batch(REMOVE_AUTO_UPDATES)?;
            transaction.pragma_update(None, "user_version", 11)?;
        }
        if version < 12 {
            transaction.execute_batch(EXPLICIT_EXCLUSIONS)?;
            transaction.pragma_update(None, "user_version", 12)?;
        }
        if version < 13 {
            transaction.execute_batch(MOD_SOURCE_URL)?;
            transaction.pragma_update(None, "user_version", 13)?;
        }
        if version < 14 {
            transaction.execute_batch(MOD_LOADER)?;
            transaction.pragma_update(None, "user_version", 14)?;
        }
        if version < 15 {
            transaction.execute_batch(JOURNAL_PROGRESS)?;
            transaction.pragma_update(None, "user_version", 15)?;
        }
        if version < 16 {
            transaction.execute_batch(UPDATE_CHECKS)?;
            transaction.pragma_update(None, "user_version", 16)?;
        }
        if version < 17 {
            transaction.execute_batch(CONFIG_OVERRIDES)?;
            transaction.pragma_update(None, "user_version", 17)?;
        }
        if version < 18 {
            transaction.execute_batch(ERROR_HISTORY)?;
            transaction.pragma_update(None, "user_version", 18)?;
        }
        if version < 19 {
            transaction.execute_batch(ERROR_SEVERITY)?;
            transaction.pragma_update(None, "user_version", 19)?;
        }
        if version < 20 {
            transaction.execute_batch(DEDUPLICATE_UPDATE_ERRORS)?;
            transaction.pragma_update(None, "user_version", 20)?;
        }
        if version < 21 {
            transaction.execute_batch(OWNERSHIP_PRIORITY)?;
            transaction.pragma_update(None, "user_version", 21)?;
        }
        if version < 22 {
            transaction.execute_batch(COMBINE_REPEAT_ERRORS)?;
            transaction.pragma_update(None, "user_version", 22)?;
        }
        if version < 23 {
            let has_overrider = transaction
                .prepare("PRAGMA table_info(ownership_priority)")?
                .query_map([], |row| row.get::<_, String>(1))?
                .collect::<Result<Vec<_>, _>>()?
                .iter()
                .any(|column| column == "overrider_mod_id");
            if !has_overrider {
                transaction.execute_batch("ALTER TABLE ownership_priority ADD COLUMN overrider_mod_id TEXT REFERENCES mods(id) ON DELETE CASCADE;")?;
            }
            transaction.execute_batch(REPAIR_OWNERSHIP_PRIORITY)?;
            transaction.pragma_update(None, "user_version", 23)?;
        }
        if version < 24 {
            let has_restore = transaction
                .prepare("PRAGMA table_info(ownership_priority)")?
                .query_map([], |row| row.get::<_, String>(1))?
                .collect::<Result<Vec<_>, _>>()?
                .iter()
                .any(|column| column == "restore");
            if !has_restore {
                transaction.execute_batch(OWNERSHIP_SKIP)?;
            }
            transaction.pragma_update(None, "user_version", 24)?;
        }
        if version < 25 {
            transaction.execute_batch(DEPLOYMENT_PROFILES)?;
            if transaction.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='deployments')", [], |row| row.get::<_, bool>(0))? {
                transaction.execute("INSERT OR IGNORE INTO profile_selections (profile_id,mod_id,version) SELECT d.profile_id,v.mod_id,v.version FROM deployments d JOIN mod_versions v ON v.id=d.version_id WHERE d.status='enabled'", [])?;
            }
            transaction.pragma_update(None, "user_version", 25)?;
        }
        if version < 26 {
            let exists = transaction
                .prepare("PRAGMA table_info(version_dependencies)")?
                .query_map([], |row| row.get::<_, String>(1))?
                .collect::<Result<Vec<_>, _>>()?
                .iter()
                .any(|name| name == "optional");
            if !exists {
                transaction.execute_batch(OPTIONAL_DEPENDENCIES)?;
            }
            transaction.pragma_update(None, "user_version", 26)?;
        }
        if version < 27 {
            transaction.execute_batch(HISTORY_INDEXES)?;
            transaction.pragma_update(None, "user_version", 27)?;
        }
        transaction.commit()?;
        Ok(())
    }

    fn backup_before_migration(&self, version: i64) -> Result<(), CoreError> {
        let directory = self
            .path
            .parent()
            .ok_or_else(|| CoreError::Catalog("invalid catalog backup folder".into()))?
            .join("backups");
        fs::create_dir_all(&directory)?;
        let name = format!("catalog-v{version}-{}.sqlite3", uuid::Uuid::new_v4());
        let target = directory.join(name);
        let connection =
            Connection::open_with_flags(&self.path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let mut destination = Connection::open(&target)?;
        let backup = rusqlite::backup::Backup::new(&connection, &mut destination)
            .map_err(|error| CoreError::Catalog(error.to_string()))?;
        backup
            .run_to_completion(100, std::time::Duration::from_millis(5), None)
            .map_err(|error| CoreError::Catalog(error.to_string()))?;
        Ok(())
    }

    pub fn export_catalog(&self, path: String) -> Result<(), CoreError> {
        let target = Path::new(&path);
        if !target.is_absolute() || target.parent().is_none_or(|parent| !parent.is_dir()) {
            return Err(CoreError::Catalog(
                "choose an absolute backup path in an existing folder".into(),
            ));
        }
        if target == self.path || target.exists() {
            return Err(CoreError::Catalog(
                "the backup destination already exists; choose a new file".into(),
            ));
        }
        let connection = self.connect()?;
        let mut destination = Connection::open(target)?;
        let backup = rusqlite::backup::Backup::new(&connection, &mut destination)
            .map_err(|error| CoreError::Catalog(error.to_string()))?;
        if let Err(error) = backup.run_to_completion(100, std::time::Duration::from_millis(5), None)
        {
            drop(backup);
            drop(destination);
            fs::remove_file(target)?;
            return Err(CoreError::Catalog(error.to_string()));
        }
        Ok(())
    }

    pub fn import_catalog(&self, path: String, confirm: bool) -> Result<(), CoreError> {
        if !confirm {
            return Err(CoreError::Catalog(
                "confirm catalog import before replacing the current database".into(),
            ));
        }
        let source = Path::new(&path);
        if !source.is_absolute()
            || !source.is_file()
            || fs::symlink_metadata(source)?.file_type().is_symlink()
        {
            return Err(CoreError::Catalog(
                "choose a regular catalog backup file".into(),
            ));
        }
        if fs::canonicalize(&self.path)
            .is_ok_and(|current| fs::canonicalize(source).is_ok_and(|source| current == source))
        {
            return Err(CoreError::Catalog(
                "the backup must not be the current catalog".into(),
            ));
        }
        let incoming =
            Connection::open_with_flags(source, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let version: i64 = incoming.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version <= 0 || version > SCHEMA_VERSION {
            return Err(CoreError::Catalog(format!(
                "unsupported catalog database version {version}"
            )));
        }
        if incoming.query_row("PRAGMA quick_check", [], |row| row.get::<_, String>(0))? != "ok" {
            return Err(CoreError::Catalog("catalog integrity check failed".into()));
        }
        for table in [
            "profiles",
            "mods",
            "mod_versions",
            "version_files",
            "deployments",
            "file_ownership",
        ] {
            if !incoming.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
                [table],
                |row| row.get::<_, bool>(0),
            )? {
                return Err(CoreError::Catalog(format!(
                    "invalid catalog backup: missing {table}"
                )));
            }
        }
        let parent = self
            .path
            .parent()
            .ok_or_else(|| CoreError::Catalog("invalid catalog folder".into()))?;
        let temporary = tempfile::NamedTempFile::new_in(parent)?;
        let temp_path = temporary.path().to_path_buf();
        let mut destination = Connection::open(&temp_path)?;
        let backup = rusqlite::backup::Backup::new(&incoming, &mut destination)
            .map_err(|error| CoreError::Catalog(error.to_string()))?;
        backup
            .run_to_completion(100, std::time::Duration::from_millis(5), None)
            .map_err(|error| CoreError::Catalog(error.to_string()))?;
        drop(backup);
        drop(destination);
        let temp_catalog = Catalog::new(&temp_path);
        let mut migrated = Connection::open(&temp_path)?;
        temp_catalog.migrate(&mut migrated)?;
        drop(migrated);
        let current = self.connect()?;
        let transaction = current.unchecked_transaction()?;
        let staged: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM operation_journal WHERE state='pending'",
            [],
            |row| row.get(0),
        )?;
        if staged > 0 {
            return Err(CoreError::Catalog(
                "resolve pending deployment recovery before importing a catalog".into(),
            ));
        }
        let imported = Connection::open(&temp_path)?;
        let pending: i64 = imported.query_row(
            "SELECT COUNT(*) FROM operation_journal WHERE state='pending'",
            [],
            |row| row.get(0),
        )?;
        if pending > 0 {
            return Err(CoreError::Catalog(
                "the backup has pending deployment recovery; resolve it before importing".into(),
            ));
        }
        drop(imported);
        let snapshot = parent.join(format!(
            "catalog-before-import-{}.sqlite3",
            uuid::Uuid::new_v4()
        ));
        self.export_catalog(snapshot.to_string_lossy().into_owned())?;
        transaction.commit()?;
        drop(current);
        let mut destination = Connection::open(&self.path)?;
        let imported = Connection::open(&temp_path)?;
        let backup = rusqlite::backup::Backup::new(&imported, &mut destination)
            .map_err(|error| CoreError::Catalog(error.to_string()))?;
        backup
            .run_to_completion(100, std::time::Duration::from_millis(5), None)
            .map_err(|error| CoreError::Catalog(error.to_string()))?;
        Ok(())
    }
}

pub fn catalog_path(directory: &Path) -> PathBuf {
    directory.join("catalog.sqlite3")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mod_deployment_lock_rejects_duplicate_mods_without_blocking_other_mods() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        catalog.connect().unwrap();
        let first = catalog.begin_mod_deployment("sample").unwrap();
        assert!(
            catalog
                .begin_mod_deployment("SAMPLE")
                .unwrap_err()
                .to_string()
                .contains("already being deployed")
        );
        let other = catalog.begin_mod_deployment("other").unwrap();
        drop(first);
        drop(other);
        assert!(catalog.begin_mod_deployment("sample").is_ok());
    }
    use rusqlite::OptionalExtension;

    #[test]
    fn exports_and_imports_database_only_and_backs_up_migrations() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(&root.path().join("data")));
        let connection = catalog.connect().unwrap();
        connection
            .execute(
                "INSERT INTO mods (id,name,source_type) VALUES ('sample','Sample','folder')",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO settings (key,value) VALUES ('marker','old')",
                [],
            )
            .unwrap();
        drop(connection);
        let backup = root.path().join("backup.sqlite3");
        catalog
            .export_catalog(backup.to_string_lossy().into_owned())
            .unwrap();
        assert!(backup.is_file());
        let connection = catalog.connect().unwrap();
        connection
            .execute("UPDATE settings SET value='new' WHERE key='marker'", [])
            .unwrap();
        drop(connection);
        catalog
            .import_catalog(backup.to_string_lossy().into_owned(), true)
            .unwrap();
        let connection = catalog.connect().unwrap();
        assert_eq!(
            connection
                .query_row("SELECT value FROM settings WHERE key='marker'", [], |row| {
                    row.get::<_, String>(0)
                })
                .unwrap(),
            "old"
        );
        assert!(
            connection
                .query_row("SELECT 1 FROM mods WHERE id='sample'", [], |_| Ok(()))
                .optional()
                .unwrap()
                .is_some()
        );
        drop(connection);
        assert!(
            fs::read_dir(root.path().join("data"))
                .unwrap()
                .filter_map(Result::ok)
                .any(|entry| entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("catalog-before-import-"))
        );
        let migration = Catalog::new(catalog_path(&root.path().join("migration")));
        let connection = migration.connect().unwrap();
        connection
            .execute("ALTER TABLE mods DROP COLUMN loader", [])
            .unwrap();
        connection
            .execute("DROP TABLE journal_progress", [])
            .unwrap();
        connection.execute("DROP TABLE update_checks", []).unwrap();
        connection
            .execute("ALTER TABLE version_files DROP COLUMN config_override", [])
            .unwrap();
        connection.execute("DROP TABLE error_history", []).unwrap();
        connection.pragma_update(None, "user_version", 13).unwrap();
        drop(connection);
        migration.connect().unwrap();
        assert!(
            fs::read_dir(root.path().join("migration/backups"))
                .unwrap()
                .filter_map(Result::ok)
                .any(|entry| entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("catalog-v13-"))
        );
    }

    #[test]
    fn initializes_the_schema_and_reopens_it_without_duplicate_migrations() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(&root.path().join("data")));
        let connection = catalog.connect().unwrap();
        let version: i64 = connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        let count: i64 = connection
            .query_row("SELECT COUNT(*) FROM profiles", [], |row| row.get(0))
            .unwrap();
        let foreign_keys: i64 = connection
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
            .unwrap();
        assert_eq!((version, count, foreign_keys), (SCHEMA_VERSION, 1, 1));
        drop(connection);
        let connection = catalog.connect().unwrap();
        let count: i64 = connection
            .query_row("SELECT COUNT(*) FROM profiles", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn rejects_a_newer_database_without_modifying_it() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        let connection = catalog.connect().unwrap();
        connection
            .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
        drop(connection);
        assert!(
            matches!(catalog.connect(), Err(CoreError::Catalog(message)) if message.contains("newer"))
        );
    }

    #[test]
    fn repairs_old_ownership_priority_schema_without_losing_priorities() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        let connection = catalog.connect().unwrap();
        connection.execute_batch("DROP TABLE ownership_priority; CREATE TABLE ownership_priority (profile_id INTEGER NOT NULL REFERENCES profiles(id), destination TEXT NOT NULL, mod_id TEXT NOT NULL REFERENCES mods(id), version_file_id INTEGER NOT NULL REFERENCES version_files(id), backup_id INTEGER, PRIMARY KEY(profile_id,destination,mod_id)); INSERT INTO mods (id,name,source_type) VALUES ('a','A','folder'),('b','B','folder'); INSERT INTO mod_versions (id,mod_id,version,payload_path) VALUES (1,'a','1','a'); INSERT INTO version_files (id,version_id,relative_path,destination,sha256,size_bytes) VALUES (1,1,'a','plugins/a.asi','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',1); INSERT INTO ownership_priority (profile_id,destination,mod_id,version_file_id) VALUES (1,'plugins/a.asi','a',1); PRAGMA user_version=22;").unwrap();
        drop(connection);
        let connection = catalog.connect().unwrap();
        let result: (String, String) = connection
            .query_row(
                "SELECT mod_id,overrider_mod_id FROM ownership_priority",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(result, ("a".into(), "a".into()));
        let columns = connection
            .prepare("PRAGMA table_info(ownership_priority)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert!(columns.contains(&"overrider_mod_id".into()));
    }

    #[test]
    fn removes_the_retired_automatic_update_setting() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(root.path()));
        let connection = catalog.connect().unwrap();
        connection
            .execute(
                "INSERT INTO settings (key,value) VALUES ('auto_updates','true')",
                [],
            )
            .unwrap();
        connection
            .execute(
                "ALTER TABLE version_files DROP COLUMN explicit_exclusion",
                [],
            )
            .unwrap();
        connection
            .execute("ALTER TABLE mods DROP COLUMN source_url", [])
            .unwrap();
        connection
            .execute("ALTER TABLE mods DROP COLUMN loader", [])
            .unwrap();
        connection
            .execute("DROP TABLE journal_progress", [])
            .unwrap();
        connection.execute("DROP TABLE update_checks", []).unwrap();
        connection
            .execute("ALTER TABLE version_files DROP COLUMN config_override", [])
            .unwrap();
        connection.execute("DROP TABLE error_history", []).unwrap();
        connection.pragma_update(None, "user_version", 10).unwrap();
        drop(connection);
        let connection = catalog.connect().unwrap();
        let count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM settings WHERE key='auto_updates'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn upgrades_existing_file_rows_to_optional_destinations() {
        let root = tempfile::tempdir().unwrap();
        let path = catalog_path(root.path());
        let connection = Connection::open(&path).unwrap();
        connection.execute_batch("PRAGMA user_version=1; CREATE TABLE settings (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL); CREATE TABLE profiles (id INTEGER PRIMARY KEY); INSERT INTO profiles VALUES (1); CREATE TABLE mods (id TEXT PRIMARY KEY); CREATE TABLE mod_versions (id INTEGER PRIMARY KEY); INSERT INTO mod_versions VALUES (1); CREATE TABLE version_files (id INTEGER PRIMARY KEY, version_id INTEGER NOT NULL, relative_path TEXT NOT NULL, destination TEXT NOT NULL, sha256 TEXT NOT NULL, size_bytes INTEGER NOT NULL); CREATE TABLE backups (id INTEGER PRIMARY KEY, profile_id INTEGER, destination TEXT, backup_path TEXT, sha256 TEXT, created_at TEXT); CREATE TABLE operation_journal (id INTEGER PRIMARY KEY, profile_id INTEGER, state TEXT, plan TEXT); CREATE TABLE history (id INTEGER PRIMARY KEY, profile_id INTEGER, mod_id TEXT, action TEXT, detail TEXT, created_at TEXT);").unwrap();
        connection
            .execute(
                "INSERT INTO version_files VALUES (1, 1, 'plugins/a.asi', 'plugins/a.asi', ?1, 3)",
                [format!("{:0<64}", "a")],
            )
            .unwrap();
        drop(connection);
        let catalog = Catalog::new(path);
        let connection = catalog.connect().unwrap();
        let destination: String = connection
            .query_row(
                "SELECT destination FROM version_files WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(destination, "plugins/a.asi");
        connection.execute("INSERT INTO version_files (version_id, relative_path, destination, sha256, size_bytes) VALUES (1, 'vmod.json', NULL, ?1, 0)", [format!("{:0<64}", "a")]).unwrap();
    }
}
