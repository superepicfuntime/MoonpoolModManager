use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The catalog folder and the machine-local folder with logs and WebView data.
/// Some platforms use the same path for both.
pub struct DataFolders {
    pub data: PathBuf,
    pub local: PathBuf,
}

/// Moves data saved under an earlier application identifier. Returns whether
/// anything moved. On failure the legacy folders are left in use.
pub fn migrate(legacy: &DataFolders, current: &DataFolders) -> io::Result<bool> {
    let catalog = |folder: &Path| super::catalog::catalog_path(folder).exists();
    if catalog(&current.data) || !catalog(&legacy.data) {
        return Ok(false);
    }
    // An older version that is still running would recreate an empty catalog.
    // Its WebView keeps files open here, so on Windows this move fails first.
    let moved_local = legacy.local != legacy.data && legacy.local.is_dir();
    let kept_local = moved_local && current.local.exists();
    if kept_local {
        let probe = legacy.local.with_extension("moving");
        fs::rename(&legacy.local, &probe)?;
        fs::rename(&probe, &legacy.local)?;
    } else if moved_local {
        fs::rename(&legacy.local, &current.local)?;
    }
    let result = move_data(&legacy.data, &current.data);
    if result.is_err() && moved_local && !kept_local {
        fs::rename(&current.local, &legacy.local)?;
    }
    result.map(|()| true)
}

fn move_data(legacy: &Path, current: &Path) -> io::Result<()> {
    if current.exists() {
        // Only succeeds for an empty folder, so unknown files are never replaced.
        fs::remove_dir(current)?;
    }
    fs::rename(legacy, current)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::catalog::{Catalog, catalog_path};

    fn setup() -> (tempfile::TempDir, DataFolders, DataFolders) {
        let root = tempfile::tempdir().unwrap();
        let folders = |name: &str| DataFolders {
            data: root.path().join("roaming").join(name),
            local: root.path().join("local").join(name),
        };
        let (legacy, current) = (folders("old.name"), folders("new"));
        Catalog::new(catalog_path(&legacy.data))
            .set_strategy("copy".into())
            .unwrap();
        fs::create_dir(legacy.data.join("backups")).unwrap();
        fs::write(legacy.data.join("backups/catalog-v1.sqlite3"), b"backup").unwrap();
        fs::create_dir_all(legacy.local.join("EBWebView")).unwrap();
        fs::write(legacy.local.join("EBWebView/preferences"), b"sort").unwrap();
        (root, legacy, current)
    }

    fn strategy(folder: &Path) -> String {
        Catalog::new(catalog_path(folder)).strategy().unwrap()
    }

    #[test]
    fn moves_the_catalog_backups_and_preferences_once() {
        let (_root, legacy, current) = setup();
        assert!(migrate(&legacy, &current).unwrap());
        assert_eq!(strategy(&current.data), "copy");
        assert!(current.data.join("backups/catalog-v1.sqlite3").is_file());
        assert!(current.local.join("EBWebView/preferences").is_file());
        assert!(!legacy.data.exists() && !legacy.local.exists());
        assert!(!migrate(&legacy, &current).unwrap());
    }

    #[test]
    fn never_replaces_an_existing_catalog() {
        let (_root, legacy, current) = setup();
        Catalog::new(catalog_path(&current.data))
            .set_strategy("symlink".into())
            .unwrap();
        assert!(!migrate(&legacy, &current).unwrap());
        assert_eq!(strategy(&current.data), "symlink");
        assert_eq!(strategy(&legacy.data), "copy");
    }

    #[test]
    fn a_blocked_destination_leaves_the_legacy_folders_in_use() {
        let (_root, legacy, current) = setup();
        fs::create_dir_all(&current.data).unwrap();
        fs::write(current.data.join("unknown.txt"), b"keep").unwrap();
        migrate(&legacy, &current).unwrap_err();
        assert_eq!(strategy(&legacy.data), "copy");
        assert!(legacy.local.join("EBWebView/preferences").is_file());
        assert!(current.data.join("unknown.txt").is_file());
    }

    #[cfg(windows)]
    #[test]
    fn a_running_older_version_postpones_the_move() {
        for local_exists in [false, true] {
            let (_root, legacy, current) = setup();
            if local_exists {
                fs::create_dir_all(&current.local).unwrap();
            }
            let open = fs::File::open(legacy.local.join("EBWebView/preferences")).unwrap();
            migrate(&legacy, &current).unwrap_err();
            assert_eq!(strategy(&legacy.data), "copy");
            assert!(!current.data.exists());
            drop(open);
            assert!(migrate(&legacy, &current).unwrap());
            assert_eq!(strategy(&current.data), "copy");
        }
    }
}
