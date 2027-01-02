use std::collections::BTreeMap;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::{catalog::Catalog, error::CoreError, exclusions, import::CatalogMod, paths};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnershipClaim {
    pub mod_id: String,
    pub name: String,
    pub version: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnershipConflict {
    pub destination: String,
    pub owner: Option<OwnershipClaim>,
    pub claimants: Vec<OwnershipClaim>,
    #[serde(default)]
    pub resolved: bool,
    #[serde(default)]
    pub resolved_claimants: Vec<String>,
}

impl Catalog {
    pub fn ownership_conflicts(&self) -> Result<Vec<OwnershipConflict>, CoreError> {
        let connection = self.connect()?;
        let mods = Self::basic_mods_connection(&connection)?;
        conflicts(&connection, &mods)
    }
}

pub(super) fn conflicts(
    connection: &Connection,
    mods: &[CatalogMod],
) -> Result<Vec<OwnershipConflict>, CoreError> {
    let mut grouped: BTreeMap<String, OwnershipConflict> = BTreeMap::new();
    let mut owners = connection.prepare("SELECT o.destination,m.id,m.name,v.version FROM file_ownership o JOIN version_files f ON f.id=o.version_file_id JOIN mod_versions v ON v.id=f.version_id JOIN mods m ON m.id=v.mod_id WHERE o.profile_id=(SELECT id FROM active_profile) ORDER BY o.destination")?;
    for row in owners.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
        ))
    })? {
        let (destination, mod_id, name, version) = row?;
        let key = destination_key(&destination)?;
        let entry = grouped.entry(key).or_insert_with(|| OwnershipConflict {
            destination,
            owner: None,
            claimants: Vec::new(),
            resolved: false,
            resolved_claimants: Vec::new(),
        });
        entry.owner = Some(OwnershipClaim {
            mod_id,
            name,
            version,
            status: "enabled".into(),
        });
    }
    let mut claims = connection.prepare("SELECT f.destination,f.explicit_destination,f.exclusion_override,f.explicit_exclusion,f.config_override FROM version_files f JOIN mod_versions v ON v.id=f.version_id WHERE v.mod_id=?1 AND v.version=?2 AND f.destination IS NOT NULL ORDER BY f.destination")?;
    for mod_item in mods.iter().filter(|item| item.status != "disabled") {
        let matcher = exclusions::matcher(connection, &mod_item.id)?;
        for row in claims.query_map([&mod_item.id, &mod_item.version], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, bool>(1)?,
                row.get::<_, bool>(2)?,
                row.get::<_, bool>(3)?,
                row.get::<_, Option<bool>>(4)?,
            ))
        })? {
            let (destination, explicit, override_exclusion, explicit_exclusion, config_override) =
                row?;
            let key = destination_key(&destination)?;
            if paths::config_for(&destination, config_override)
                || explicit_exclusion
                || (!explicit && exclusions::automatic(&destination).is_some())
                || (!override_exclusion && matcher.is_match(&destination))
            {
                continue;
            }
            let entry = grouped.entry(key).or_insert_with(|| OwnershipConflict {
                destination,
                owner: None,
                claimants: Vec::new(),
                resolved: false,
                resolved_claimants: Vec::new(),
            });
            entry.claimants.push(OwnershipClaim {
                mod_id: mod_item.id.clone(),
                name: mod_item.name.clone(),
                version: mod_item.version.clone(),
                status: mod_item.status.clone(),
            });
        }
    }
    let priorities = if grouped.values().any(|entry| {
        entry.owner.as_ref().is_some_and(|owner| {
            entry
                .claimants
                .iter()
                .any(|claim| claim.mod_id != owner.mod_id)
        })
    }) {
        let mut query = connection.prepare("SELECT destination,mod_id,overrider_mod_id FROM ownership_priority WHERE profile_id=(SELECT id FROM active_profile)")?;
        query
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?.to_ascii_lowercase(),
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<Result<std::collections::HashSet<_>, _>>()?
    } else {
        std::collections::HashSet::new()
    };
    let mut result = Vec::new();
    for mut entry in grouped.into_values() {
        entry.claimants.sort_by(|a, b| a.mod_id.cmp(&b.mod_id));
        entry.claimants.dedup_by(|a, b| a.mod_id == b.mod_id);
        if let Some(owner) = &entry.owner {
            for claim in &entry.claimants {
                if claim.mod_id != owner.mod_id
                    && priorities.contains(&(
                        entry.destination.to_ascii_lowercase(),
                        claim.mod_id.clone(),
                        owner.mod_id.clone(),
                    ))
                {
                    entry.resolved_claimants.push(claim.mod_id.clone());
                }
            }
        }
        let distinct = entry
            .owner
            .iter()
            .chain(entry.claimants.iter())
            .map(|item| item.mod_id.to_lowercase())
            .collect::<std::collections::HashSet<_>>();
        if distinct.len() > 1 {
            entry.resolved = entry.owner.is_some()
                && entry.claimants.iter().all(|claim| {
                    claim.mod_id == entry.owner.as_ref().unwrap().mod_id
                        || entry.resolved_claimants.contains(&claim.mod_id)
                });
            result.push(entry);
        }
    }
    Ok(result)
}

pub(super) fn resolved(
    connection: &Connection,
    destination: &str,
    loser: &str,
    winner: &str,
) -> Result<bool, CoreError> {
    connection.query_row("SELECT EXISTS(SELECT 1 FROM ownership_priority WHERE profile_id=(SELECT id FROM active_profile) AND destination=?1 COLLATE NOCASE AND mod_id=?2 AND overrider_mod_id=?3)", [destination, loser, winner], |row| row.get(0)).map_err(CoreError::from)
}

fn destination_key(destination: &str) -> Result<String, CoreError> {
    let relative = paths::relative(destination)?;
    Ok(paths::key(&relative))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::catalog::catalog_path;

    #[test]
    fn reports_overlapping_staged_and_owned_files_but_not_old_versions_or_configs() {
        let directory = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(directory.path()));
        let connection = catalog.connect().unwrap();
        connection.execute_batch("INSERT INTO mods (id,name,source_type) VALUES ('a','A','folder'),('b','B','folder'),('old','Old','folder');
            INSERT INTO mod_versions (id,mod_id,version,payload_path) VALUES (1,'a','1','a'),(2,'b','1','b'),(3,'old','1','old'),(4,'old','2','old2');
            INSERT INTO version_files (id,version_id,relative_path,destination,sha256,size_bytes) VALUES
            (1,1,'a','plugins/shared.asi','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',1),
            (2,2,'b','PLUGINS/SHARED.ASI','bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',1),
            (3,1,'staged','scripts/two.luau','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',1),
            (4,2,'staged','scripts/two.luau','bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',1),
            (5,1,'config','plugins/a.ini','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',1),
            (6,2,'config','plugins/a.ini','bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',1),
            (7,3,'old','plugins/old.asi','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',1),
            (8,4,'new','plugins/new.asi','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',1),
            (9,2,'old','plugins/old.asi','bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',1),
            (10,1,'ignored','scripts/ignored.luau','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',1),
            (11,2,'ignored','scripts/ignored.luau','bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',1),
            (12,1,'docs','docs/readme.txt','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',1),
            (13,2,'docs','docs/readme.txt','bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',1);
            INSERT INTO profile_exclusions (profile_id,pattern) VALUES (1,'scripts/ignored.luau');
            INSERT INTO file_ownership (profile_id,version_file_id,destination,staged_sha256,deployment_mode) VALUES (1,1,'plugins/shared.asi','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa','copy');
            INSERT INTO deployments (profile_id,version_id,status) VALUES (1,1,'enabled');").unwrap();
        let result = catalog.ownership_conflicts().unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].destination, "plugins/shared.asi");
        assert_eq!(result[0].owner.as_ref().unwrap().mod_id, "a");
        assert_eq!(
            result[0]
                .claimants
                .iter()
                .map(|item| item.mod_id.as_str())
                .collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert_eq!(result[1].destination, "scripts/two.luau");
        assert!(result[1].owner.is_none());
        connection.execute("INSERT INTO ownership_priority (profile_id,destination,mod_id,overrider_mod_id,version_file_id) VALUES (1,'PLUGINS/SHARED.ASI','b','a',1)", []).unwrap();
        let result = catalog.ownership_conflicts().unwrap();
        assert!(result[0].resolved);
        assert_eq!(result[0].resolved_claimants, ["b"]);
        connection
            .execute(
                "UPDATE ownership_priority SET overrider_mod_id='b' WHERE mod_id='b'",
                [],
            )
            .unwrap();
        assert!(!catalog.ownership_conflicts().unwrap()[0].resolved);
    }

    #[test]
    fn diagnostics_listing_keeps_identity_without_running_configuration_discovery() {
        let directory = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(catalog_path(directory.path()));
        let connection = catalog.connect().unwrap();
        connection.execute_batch("INSERT INTO mods (id,name,source_type) VALUES ('sample','Sample','folder');
            INSERT INTO mod_versions (id,mod_id,version,payload_path) VALUES (1,'sample','1','sample');").unwrap();
        let mods = Catalog::basic_mods_connection(&connection).unwrap();
        assert_eq!(mods[0].id, "sample");
        assert_eq!(mods[0].status, "staged");
        assert_eq!(mods[0].settings_available, None);
        assert!(!mods[0].new_config_defaults);
        assert_eq!(
            Catalog::list_mods_connection(&connection).unwrap()[0].settings_available,
            Some(false)
        );
    }
}
