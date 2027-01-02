use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::blocking::{Client, Response};
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_LENGTH, LOCATION, USER_AGENT};
use reqwest::redirect::Policy;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use url::Url;
use uuid::Uuid;

use super::catalog::Catalog;
use super::error::CoreError;
use super::paths;

const API: &str = "https://api.github.com";
pub(super) const AGENT: &str = concat!("MoonpoolModManager/", env!("CARGO_PKG_VERSION"));
const MAX_DOWNLOAD: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseAsset {
    pub id: u64,
    pub name: String,
    pub url: String,
    pub size: u64,
    pub supported: bool,
    #[serde(default)]
    pub reason: Option<String>,
}

pub trait GitProvider {
    fn latest(&self, repository: &str) -> Result<Option<Release>, CoreError>;
    fn releases(
        &self,
        repository: &str,
        _include_prereleases: bool,
    ) -> Result<Vec<Release>, CoreError> {
        Ok(self.latest(repository)?.into_iter().collect())
    }
    fn download(
        &self,
        repository: &str,
        asset_id: u64,
        filename: &str,
        directory: &Path,
    ) -> Result<PathBuf, CoreError>;
}

impl GitProvider for GithubClient {
    fn latest(&self, repository: &str) -> Result<Option<Release>, CoreError> {
        GithubClient::latest(self, repository)
    }
    fn releases(
        &self,
        repository: &str,
        include_prereleases: bool,
    ) -> Result<Vec<Release>, CoreError> {
        GithubClient::releases(self, repository, include_prereleases)
    }
    fn download(
        &self,
        repository: &str,
        asset_id: u64,
        filename: &str,
        directory: &Path,
    ) -> Result<PathBuf, CoreError> {
        GithubClient::download(self, repository, asset_id, filename, directory)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub tag: String,
    pub name: String,
    pub url: String,
    pub assets: Vec<ReleaseAsset>,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub repository: Option<String>,
    #[serde(default)]
    pub runners: Vec<String>,
    #[serde(default)]
    pub linux_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateResult {
    pub repository: String,
    pub release: Option<Release>,
    pub comparison: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    pub checked_at: String,
    pub error: Option<String>,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    name: Option<String>,
    html_url: String,
    prerelease: bool,
    draft: Option<bool>,
    assets: Vec<ApiAsset>,
    body: Option<String>,
}

#[derive(Deserialize)]
struct ApiAsset {
    id: u64,
    name: String,
    browser_download_url: String,
    size: u64,
}

pub struct GithubClient {
    base: Url,
    client: Client,
    token: Option<String>,
}

impl GithubClient {
    pub fn new() -> Result<Self, CoreError> {
        Self::with_base(API, super::github_auth::token())
    }

    pub(super) fn with_base(base: &str, token: Option<String>) -> Result<Self, CoreError> {
        let client = Client::builder()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(github)?;
        Ok(Self {
            base: Url::parse(base).map_err(github)?,
            client,
            token,
        })
    }

    pub fn latest(&self, repository: &str) -> Result<Option<Release>, CoreError> {
        let repo = normalize_repository(repository)?;
        let url = self
            .base
            .join(&format!("repos/{repo}/releases/latest"))
            .map_err(github)?;
        let response = self.request(url, false)?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }

        let response = checked(response)?;
        let release: ApiRelease = response.json().map_err(github)?;
        if release.prerelease || release.draft.unwrap_or(false) {
            return Ok(None);
        }
        let release = self.release(release)?;
        if release.linux_only {
            match self.releases(repository, false) {
                Ok(releases) => {
                    return Ok(releases
                        .into_iter()
                        .find(|item| !item.linux_only)
                        .or(Some(release)));
                }
                Err(error) => {
                    log::warn!("could not look for a Windows release for {repository}: {error}")
                }
            }
        }
        Ok(Some(release))
    }

    pub fn releases(
        &self,
        repository: &str,
        include_prereleases: bool,
    ) -> Result<Vec<Release>, CoreError> {
        let repo = normalize_repository(repository)?;
        let url = self
            .base
            .join(&format!("repos/{repo}/releases?per_page=30"))
            .map_err(github)?;
        let response = self.request(url, false)?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(Vec::new());
        }
        let releases: Vec<ApiRelease> = checked(response)?.json().map_err(github)?;
        releases
            .into_iter()
            .filter(|release| {
                !release.draft.unwrap_or(false) && (include_prereleases || !release.prerelease)
            })
            .map(|release| self.release(release))
            .filter(|release| !release.as_ref().is_ok_and(|release| release.linux_only))
            .collect()
    }

    fn release(&self, release: ApiRelease) -> Result<Release, CoreError> {
        let release_url = Url::parse(&release.html_url).map_err(github)?;
        if !matches!(
            release_url.host_str(),
            Some("github.com" | "www.github.com")
        ) || release_url.scheme() != "https"
        {
            return Err(CoreError::Github(
                "release page URL is not GitHub-hosted".into(),
            ));
        }
        let mut assets = Vec::new();
        for asset in release.assets {
            let url = Url::parse(&asset.browser_download_url).map_err(github)?;
            if !github_host(&url) {
                return Err(CoreError::Github(
                    "release asset URL is not GitHub-hosted".into(),
                ));
            }
            let supported = supported(&asset.name);
            let linux = super::platform::linux_asset(&asset.name);
            assets.push(ReleaseAsset {
                id: asset.id,
                name: asset.name,
                url: url.to_string(),
                size: asset.size,
                supported,
                reason: linux.then(|| "Linux-only asset; Moonpool runs on Windows".into()),
            });
        }
        assets.sort_by(|a, b| {
            b.supported
                .cmp(&a.supported)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        let linux_only = super::platform::linux_only(&release.name.clone().unwrap_or_default())
            || super::platform::linux_only(release.body.as_deref().unwrap_or_default())
            || (!assets.is_empty()
                && assets
                    .iter()
                    .all(|asset| super::platform::linux_asset(&asset.name)));
        if linux_only {
            for asset in &mut assets {
                asset.supported = false;
                asset.reason = Some("Linux-only asset; Moonpool runs on Windows".into());
            }
        }
        let runners = super::platform::runners(&format!(
            "{}\n{}",
            release.name.as_deref().unwrap_or_default(),
            release.body.as_deref().unwrap_or_default()
        ));
        Ok(Release {
            tag: release.tag_name,
            name: release.name.unwrap_or_default(),
            url: release.html_url,
            assets,
            prerelease: release.prerelease,
            repository: None,
            runners,
            linux_only,
        })
    }

    pub fn download(
        &self,
        repository: &str,
        asset_id: u64,
        filename: &str,
        directory: &Path,
    ) -> Result<PathBuf, CoreError> {
        let repo = normalize_repository(repository)?;
        paths::component(filename)?;
        if !supported(filename) {
            return Err(CoreError::Github(
                "only .zip, .vmod, .7z, .rar, .asi and .dll assets can be staged".into(),
            ));
        }
        self.download_file(&repo, asset_id, filename, directory, MAX_DOWNLOAD)
    }

    pub fn download_app_asset(
        &self,
        repository: &str,
        asset_id: u64,
        filename: &str,
        directory: &Path,
    ) -> Result<PathBuf, CoreError> {
        let repo = normalize_repository(repository)?;
        paths::component(filename)?;
        if filename != "SHA256SUMS.txt"
            && filename != "Moonpool.exe"
            && !(filename.starts_with("Moonpool_") && filename.ends_with("_x64-portable.exe"))
        {
            return Err(CoreError::Github(
                "unsupported Moonpool release asset".into(),
            ));
        }
        self.download_file(&repo, asset_id, filename, directory, 256 * 1024 * 1024)
    }

    fn download_file(
        &self,
        repo: &str,
        asset_id: u64,
        filename: &str,
        directory: &Path,
        limit: u64,
    ) -> Result<PathBuf, CoreError> {
        let url = self
            .base
            .join(&format!("repos/{repo}/releases/assets/{asset_id}"))
            .map_err(github)?;
        let response = checked(self.request(url, true)?)?;
        let expected = response
            .headers()
            .get(CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok());
        if expected.is_some_and(|size| size > limit) {
            return Err(CoreError::Github(if limit == MAX_DOWNLOAD {
                "download exceeds the 2 GB limit".into()
            } else {
                "download exceeds the size limit".into()
            }));
        }
        fs::create_dir_all(directory)?;
        let target = directory.join(Uuid::new_v4().to_string()).join(filename);
        fs::create_dir_all(
            target
                .parent()
                .ok_or_else(|| CoreError::Github("invalid download folder".into()))?,
        )?;
        let mut file = File::create_new(&target)?;
        let mut reader = response.take(limit + 1);
        let result = std::io::copy(&mut reader, &mut file)
            .map_err(CoreError::from)
            .and_then(|size| {
                if size > limit {
                    Err(CoreError::Github(if limit == MAX_DOWNLOAD {
                        "download exceeds the 2 GB limit".into()
                    } else {
                        "download exceeds the size limit".into()
                    }))
                } else if expected.is_some_and(|expected| expected != size) {
                    Err(CoreError::Github(
                        "download size did not match the response length".into(),
                    ))
                } else {
                    Ok(())
                }
            });
        drop(file);
        if let Err(error) = result {
            fs::remove_file(&target)?;
            if let Some(parent) = target.parent() {
                fs::remove_dir(parent)?;
            }
            return Err(error);
        }
        Ok(target)
    }

    fn request(&self, mut url: Url, binary: bool) -> Result<Response, CoreError> {
        for _ in 0..6 {
            if !github_host(&url) && url.host_str() != self.base.host_str() {
                return Err(CoreError::Github("refusing a non-GitHub redirect".into()));
            }
            let mut request = self
                .client
                .get(url.clone())
                .header(USER_AGENT, AGENT)
                .header(
                    ACCEPT,
                    if binary {
                        "application/octet-stream"
                    } else {
                        "application/vnd.github+json"
                    },
                );
            if url.host_str() == Some("api.github.com")
                && let Some(token) = &self.token
            {
                request = request.header(AUTHORIZATION, format!("Bearer {token}"));
            }
            let response = request.send().map_err(github)?;
            if response.status().is_redirection() {
                let location = response
                    .headers()
                    .get(LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or_else(|| {
                        CoreError::Github("GitHub redirect had no destination".into())
                    })?;
                url = url.join(location).map_err(github)?;
                if !github_host(&url) {
                    return Err(CoreError::Github("refusing a non-GitHub redirect".into()));
                }
                continue;
            }
            return Ok(response);
        }
        Err(CoreError::Github("too many GitHub redirects".into()))
    }
}

impl Catalog {
    pub fn update_checks(&self) -> Result<HashMap<String, UpdateCheck>, CoreError> {
        let connection = self.connect()?;
        let mut query = connection.prepare("SELECT m.id, COALESCE(c.checked_at,m.last_checked_at), c.error FROM mods m LEFT JOIN update_checks c ON c.mod_id=m.id WHERE m.repository IS NOT NULL AND (c.checked_at IS NOT NULL OR m.last_checked_at IS NOT NULL) UNION SELECT c.mod_id,c.checked_at,c.error FROM update_checks c WHERE c.mod_id='vise' OR EXISTS(SELECT 1 FROM mods m WHERE m.id=c.mod_id)")?;
        let rows = query.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                UpdateCheck {
                    checked_at: row.get(1)?,
                    error: row.get(2)?,
                },
            ))
        })?;
        rows.collect::<Result<HashMap<_, _>, _>>()
            .map_err(CoreError::from)
    }

    pub fn check_repository(
        &self,
        repository: String,
        client: &impl GitProvider,
    ) -> Result<Option<Release>, CoreError> {
        if super::web_sources::website(&repository) {
            let web = super::web_sources::WebSources::new()?;
            if let Some(git) = web.git_repository(&repository)? {
                match self.check_repository(git.clone(), client) {
                    Ok(Some(mut release)) => {
                        release.repository = Some(git);
                        return Ok(Some(release));
                    }
                    Ok(None) => {}
                    Err(error) => {
                        log::warn!("could not check linked Git release; trying website: {error}")
                    }
                }
            }
            return web.page(&repository).map(Some);
        }
        let normalized = super::git_sources::normalize_repository(&repository)?;
        let connection = self.connect()?;
        let loader = if normalized.eq_ignore_ascii_case("letilav0/vise")
            || normalized.eq_ignore_ascii_case("https://github.com/letilav0/vise")
        {
            Some(super::import::loader_id(&connection)?.unwrap_or_else(|| "vise".into()))
        } else {
            None
        };
        match client.latest(&normalized) {
            Ok(release) => {
                if let Some(id) = loader {
                    Self::record_check(&connection, &id, None)?;
                }
                self.cache_repository_release(normalized, release)
            }
            Err(error) => {
                if let Some(id) = loader {
                    Self::record_check(&connection, &id, Some(&error.to_string()))?;
                }
                Err(error)
            }
        }
    }

    pub fn mod_releases(
        &self,
        mod_id: String,
        include_prereleases: bool,
        client: &impl GitProvider,
    ) -> Result<Vec<Release>, CoreError> {
        let connection = self.connect()?;
        let repository: Option<String> = connection
            .query_row(
                "SELECT repository FROM mods WHERE id=?1",
                [&mod_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        let repository = match repository {
            Some(repository) => repository,
            None => {
                let source = connection
                    .query_row(
                        "SELECT source_url FROM mods WHERE id=?1",
                        [&mod_id],
                        |row| row.get::<_, Option<String>>(0),
                    )
                    .optional()?
                    .flatten()
                    .ok_or_else(|| {
                        CoreError::Github(
                            "link a Git repository or enter a mod source URL first".into(),
                        )
                    })?;
                if let Some(git) = super::git_sources::repository_from_source(&source) {
                    git
                } else if !super::web_sources::website(&source) {
                    return Err(CoreError::Github("automatic update checking is not supported for this source; open the mod page to check manually".into()));
                } else {
                    source
                }
            }
        };
        let version: String = connection.query_row("SELECT v.version FROM mod_versions v LEFT JOIN deployments d ON d.version_id=v.id AND d.profile_id=(SELECT id FROM active_profile) WHERE v.mod_id=?1 ORDER BY CASE WHEN d.status='disabled' THEN 2 ELSE 0 END, v.imported_at DESC, v.id DESC LIMIT 1", [&mod_id], |row| row.get(0))?;
        let releases = if super::web_sources::website(&repository) {
            let web = super::web_sources::WebSources::new()?;
            if let Some(git) = web.git_repository(&repository)? {
                match client.releases(&git, include_prereleases) {
                    Ok(releases) if !releases.is_empty() => releases
                        .into_iter()
                        .map(|mut release| {
                            release.repository = Some(git.clone());
                            release
                        })
                        .collect(),
                    Ok(_) => web.page(&repository).into_iter().collect(),
                    Err(error) => {
                        log::warn!("could not list linked Git releases; trying website: {error}");
                        web.page(&repository).into_iter().collect()
                    }
                }
            } else {
                web.page(&repository).into_iter().collect()
            }
        } else {
            client.releases(&repository, include_prereleases)?
        };
        Ok(releases
            .into_iter()
            .filter(|release| {
                !release.linux_only
                    && !release.tag.trim().is_empty()
                    && matches!(compare(&version, &release.tag), "newer" | "manual")
            })
            .collect())
    }

    pub fn set_repository(
        &self,
        mod_id: String,
        repository: Option<String>,
    ) -> Result<Option<String>, CoreError> {
        paths::id(&mod_id)?;
        let repository = repository
            .as_deref()
            .map(super::git_sources::normalize_repository)
            .transpose()?;
        let connection = self.connect()?;
        let exists = connection
            .query_row("SELECT 1 FROM mods WHERE id=?1", [&mod_id], |_| Ok(()))
            .optional()?
            .is_some();
        if !exists {
            return Err(CoreError::InvalidImport("mod not found".into()));
        }
        if repository.is_some() {
            let manual: Option<String> = connection.query_row(
                "SELECT source_url FROM mods WHERE id=?1",
                [&mod_id],
                |row| row.get(0),
            )?;
            if manual.as_ref().is_some_and(|value| {
                !value.trim().is_empty()
                    && super::git_sources::repository_from_source(value).is_none()
            }) {
                return Err(CoreError::InvalidImport(
                    "remove the manual source URL before linking a Git repository".into(),
                ));
            }
        }
        let previous = connection
            .query_row(
                "SELECT repository FROM mods WHERE id=?1",
                [&mod_id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();
        connection.execute(
            "UPDATE mods SET repository=?1 WHERE id=?2",
            params![repository, mod_id],
        )?;
        if repository.is_some() {
            connection.execute("UPDATE mods SET source_url=NULL WHERE id=?1 AND source_url IS NOT NULL AND (source_url LIKE 'https://github.com/%' OR source_url LIKE 'https://www.github.com/%' OR source_url LIKE 'https://gitlab.com/%' OR source_url LIKE 'https://codeberg.org/%' OR source_url LIKE 'https://gitea.com/%' OR source_url LIKE 'https://git.gtahub.st/%')",[&mod_id])?;
        }
        if previous != repository {
            connection.execute("DELETE FROM update_cache WHERE mod_id=?1", [&mod_id])?;
            connection.execute("DELETE FROM update_checks WHERE mod_id=?1", [&mod_id])?;
        }
        connection.execute("INSERT INTO history (profile_id, mod_id, action, detail) VALUES ((SELECT id FROM active_profile), ?1, 'repository_linked', ?2)", params![mod_id, repository.as_deref().unwrap_or("Repository unlinked")])?;
        super::staging_recovery::write_mod(&connection, &mod_id)?;
        Ok(repository)
    }

    pub fn check_mod_updates(
        &self,
        mod_id: String,
        client: &impl GitProvider,
    ) -> Result<UpdateResult, CoreError> {
        let connection = self.connect()?;
        let (repository, source, name) = connection
            .query_row(
                "SELECT repository,source_url,name FROM mods WHERE id=?1",
                [&mod_id],
                |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()?
            .unwrap_or_default();
        let manual_source = repository.is_none() && source.is_some();
        let detected = source
            .as_deref()
            .and_then(super::git_sources::repository_from_source);
        let manual_source = manual_source && detected.is_none();
        if repository.is_none() && detected.is_some() {
            connection.execute(
                "UPDATE mods SET repository=?1,source_url=NULL WHERE id=?2",
                params![detected, mod_id],
            )?;
            connection.execute("DELETE FROM update_cache WHERE mod_id=?1", [&mod_id])?;
            super::staging_recovery::write_mod(&connection, &mod_id)?;
        }
        let repository = repository
            .or(detected)
            .or_else(|| {
                if mod_id == "vise" {
                    Some("letilav0/VISE".into())
                } else {
                    None
                }
            })
            .or_else(|| {
                super::import::loader_id(&connection)
                    .ok()
                    .flatten()
                    .filter(|id| id == &mod_id)
                    .map(|_| "letilav0/VISE".into())
            })
            .or(source)
            .ok_or_else(|| {
                CoreError::Github("link a Git repository or enter a mod source URL first".into())
            })?;
        let manual_source =
            manual_source && !super::git_sources::repository_from_source(&repository).is_some();
        if related_extension_repository(&name, &repository) {
            let message = "This linked repository appears to belong to a related extension, not this mod. Verify the source in Edit.";
            connection.execute("DELETE FROM update_cache WHERE mod_id=?1", [&mod_id])?;
            Self::record_check(&connection, &mod_id, Some(message))?;
            return Err(CoreError::Github(message.into()));
        }
        let version = connection.query_row("SELECT v.version FROM mod_versions v LEFT JOIN deployments d ON d.version_id=v.id AND d.profile_id=(SELECT id FROM active_profile) WHERE v.mod_id=?1 ORDER BY CASE WHEN d.status='disabled' THEN 2 ELSE 0 END, v.imported_at DESC, v.id DESC LIMIT 1", [&mod_id], |row| row.get::<_, String>(0))?;
        let (repository, release) = match if super::web_sources::website(&repository) {
            let web = super::web_sources::WebSources::new();
            web.and_then(|web| {
                if let Some(git) = web.git_repository(&repository)? {
                    match client.latest(&git) {
                        Ok(Some(mut release)) => {
                            release.repository = Some(git.clone());
                            return Ok((git, Some(release)));
                        }
                        Ok(None) => {}
                        Err(error) => log::warn!(
                            "could not check linked Git release; trying website: {error}"
                        ),
                    }
                }
                web.page(&repository)
                    .map(|release| (repository.clone(), Some(release)))
            })
        } else if manual_source {
            Err(CoreError::Github("automatic update checking is not supported for this source; open the mod page to check manually".into()))
        } else {
            client
                .latest(&repository)
                .map(|release| (repository.clone(), release))
        } {
            Ok(result) => {
                Self::record_check(&connection, &mod_id, None)?;
                result
            }
            Err(error) => {
                Self::record_check(&connection, &mod_id, Some(&error.to_string()))?;
                return Err(error);
            }
        };
        if release
            .as_ref()
            .is_some_and(|release| release.tag.trim().is_empty())
        {
            Self::record_check(
                &connection,
                &mod_id,
                Some("This source does not publish a version; check it manually."),
            )?;
            connection.execute("DELETE FROM update_cache WHERE mod_id=?1", [&mod_id])?;
            return Ok(UpdateResult {
                repository,
                release: None,
                comparison: "none".into(),
            });
        }
        let comparison = if release.as_ref().is_some_and(|release| release.linux_only) {
            "none"
        } else {
            release
                .as_ref()
                .map(|release| compare(&version, &release.tag))
                .unwrap_or("none")
        }
        .into();
        connection.execute("UPDATE mods SET last_checked_at=strftime('%Y-%m-%dT%H:%M:%fZ','now'), latest_tag=?1 WHERE id=?2", params![release.as_ref().map(|release| &release.tag), mod_id])?;
        if let Some(release) = &release {
            connection.execute("INSERT INTO update_cache (mod_id, repository, release_json, comparison) VALUES (?1, ?2, ?3, ?4) ON CONFLICT(mod_id) DO UPDATE SET repository=excluded.repository, release_json=excluded.release_json, comparison=excluded.comparison, checked_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')", params![mod_id, repository, serde_json::to_string(release).map_err(github)?, comparison])?;
        } else {
            connection.execute("DELETE FROM update_cache WHERE mod_id=?1", [&mod_id])?;
        }
        Ok(UpdateResult {
            repository,
            release,
            comparison,
        })
    }

    fn record_check(
        connection: &Connection,
        id: &str,
        error: Option<&str>,
    ) -> Result<(), CoreError> {
        connection.execute("INSERT INTO update_checks (mod_id,checked_at,error) VALUES (?1,strftime('%Y-%m-%dT%H:%M:%fZ','now'),?2) ON CONFLICT(mod_id) DO UPDATE SET checked_at=excluded.checked_at,error=excluded.error", params![id,error])?;
        Ok(())
    }

    pub fn cached_updates(&self) -> Result<HashMap<String, UpdateResult>, CoreError> {
        let connection = self.connect()?;
        let mut query = connection.prepare("SELECT c.mod_id, c.repository, c.release_json, c.comparison, m.name FROM update_cache c LEFT JOIN mods m ON m.id=c.mod_id WHERE (c.mod_id='vise' AND (m.id IS NULL OR m.repository IS NULL OR m.repository=c.repository)) OR m.repository=c.repository OR m.source_url=c.repository OR (m.source_url IS NOT NULL AND c.repository NOT IN ('letilav0/vise','letilav0/VISE','https://github.com/letilav0/vise','https://github.com/letilav0/VISE'))")?;
        let rows = query.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })?;
        let mut result = HashMap::new();
        for row in rows {
            let (id, repository, release, mut comparison, name) = row?;
            if name
                .as_deref()
                .is_some_and(|name| related_extension_repository(name, &repository))
            {
                continue;
            }
            let release: Release = serde_json::from_str(&release).map_err(github)?;
            if release.linux_only {
                continue;
            }
            let version = connection.query_row("SELECT v.version FROM mod_versions v LEFT JOIN deployments d ON d.version_id=v.id AND d.profile_id=(SELECT id FROM active_profile) WHERE v.mod_id=?1 ORDER BY CASE WHEN d.status='disabled' THEN 2 ELSE 0 END, v.imported_at DESC, v.id DESC LIMIT 1", [&id], |row| row.get::<_, String>(0)).optional()?;
            if let Some(version) = version {
                comparison = compare(&version, &release.tag).into();
            }
            if release.tag.trim().is_empty() {
                continue;
            }
            if comparison == "newer"
                || comparison == "manual"
                || id == "vise"
                || super::import::loader_id(&connection)?.as_deref() == Some(id.as_str())
            {
                result.insert(
                    id,
                    UpdateResult {
                        repository,
                        release: Some(release),
                        comparison,
                    },
                );
            }
        }
        Ok(result)
    }

    pub fn cache_repository_release(
        &self,
        repository: String,
        release: Option<Release>,
    ) -> Result<Option<Release>, CoreError> {
        let normalized = super::git_sources::normalize_repository(&repository)?;
        if normalized.eq_ignore_ascii_case("letilav0/vise")
            || normalized.eq_ignore_ascii_case("https://github.com/letilav0/vise")
        {
            let connection = self.connect()?;
            let loader_id = super::import::loader_id(&connection)?.unwrap_or_else(|| "vise".into());
            if let Some(release) = &release {
                let version = connection.query_row("SELECT v.version FROM mod_versions v WHERE v.mod_id=?1 ORDER BY v.imported_at DESC, v.id DESC LIMIT 1", [&loader_id], |row| row.get::<_, String>(0)).optional()?;
                let comparison = version
                    .as_deref()
                    .map(|version| compare(version, &release.tag))
                    .unwrap_or("none");
                connection.execute("INSERT INTO update_cache (mod_id, repository, release_json, comparison) VALUES (?1, ?2, ?3, ?4) ON CONFLICT(mod_id) DO UPDATE SET repository=excluded.repository, release_json=excluded.release_json, comparison=excluded.comparison, checked_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')", params![loader_id, normalized, serde_json::to_string(release).map_err(github)?, comparison])?;
            } else {
                connection.execute("DELETE FROM update_cache WHERE mod_id=?1", [&loader_id])?;
            }
        }
        Ok(release)
    }

    pub fn download_github(
        &self,
        repository: String,
        asset_id: u64,
        filename: String,
        client: &impl GitProvider,
    ) -> Result<String, CoreError> {
        if super::web_sources::website(&repository) {
            let web = super::web_sources::WebSources::new()?;
            if repository.contains("gta6mods.site") && asset_id == 0 {
                let staging = self
                    .settings()?
                    .staging_path
                    .ok_or_else(|| github("choose a staging folder in Settings first"))?;
                let directory = PathBuf::from(staging).join(".modmanager").join("downloads");
                super::import::managed_dir(&directory, &[])?;
                let path = web.gta6mods_download(&repository, &directory)?;
                return path
                    .to_str()
                    .map(str::to_owned)
                    .ok_or_else(|| github("download path cannot be represented"));
            }
            if asset_id != 0 {
                let git = web
                    .git_repository(&repository)?
                    .ok_or_else(|| github("this website did not list a Git repository"))?;
                return self.download_github(git, asset_id, filename, client);
            }
            let release = web.page(&repository)?;
            let asset = release.assets.iter().find(|asset| asset.name == filename).ok_or_else(|| github("this release has no public download; download it in your browser and import the archive"))?;
            let (url, hash) = super::web_sources::download_target(&asset.url)
                .ok_or_else(|| github("invalid mod download URL"))?;
            let staging = self
                .settings()?
                .staging_path
                .ok_or_else(|| github("choose a staging folder in Settings first"))?;
            let directory = PathBuf::from(staging).join(".modmanager").join("downloads");
            super::import::managed_dir(&directory, &[])?;
            let path = web.download(&url, &filename, &directory)?;
            if let Some(hash) = hash {
                use sha2::{Digest, Sha256};
                let mut file = File::open(&path)?;
                let mut hasher = Sha256::new();
                let mut buffer = [0u8; 65536];
                loop {
                    let count = file.read(&mut buffer)?;
                    if count == 0 {
                        break;
                    }
                    hasher.update(&buffer[..count]);
                }
                let actual = hasher
                    .finalize()
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>();
                if actual != hash.to_ascii_lowercase() {
                    std::fs::remove_file(&path)?;
                    return Err(github("download checksum did not match"));
                }
            }
            return path
                .to_str()
                .map(str::to_owned)
                .ok_or_else(|| github("download path cannot be represented"));
        }
        let staging = self
            .settings()?
            .staging_path
            .ok_or_else(|| CoreError::Github("choose a staging folder in Settings first".into()))?;
        let staging = PathBuf::from(staging);
        super::import::managed_dir(&staging, &[".modmanager", "downloads"])?;
        let directory = staging.join(".modmanager").join("downloads");
        let path = client.download(&repository, asset_id, &filename, &directory)?;
        path.to_str()
            .map(str::to_owned)
            .ok_or_else(|| CoreError::Github("download path cannot be represented".into()))
    }
}

pub fn normalize_repository(value: &str) -> Result<String, CoreError> {
    let value = value.trim();
    let parts = if value.contains("://") {
        let url = Url::parse(value).map_err(github)?;
        if url.scheme() != "https"
            || !matches!(url.host_str(), Some("github.com" | "www.github.com"))
            || url.username() != ""
            || url.password().is_some()
            || url.port().is_some()
        {
            return Err(CoreError::Github(
                "enter owner/repo or a GitHub repository URL".into(),
            ));
        }
        let parts = url.path().trim_matches('/').split('/').collect::<Vec<_>>();
        if parts.len() > 2
            && matches!(
                parts[2],
                "releases"
                    | "issues"
                    | "pulls"
                    | "actions"
                    | "wiki"
                    | "tree"
                    | "blob"
                    | "commit"
                    | "commits"
                    | "compare"
                    | "tags"
                    | "discussions"
                    | "projects"
                    | "security"
            )
        {
            parts[..2]
                .iter()
                .map(|part| (*part).to_owned())
                .collect::<Vec<_>>()
        } else {
            parts.into_iter().map(str::to_owned).collect::<Vec<_>>()
        }
    } else {
        value.split('/').map(str::to_owned).collect::<Vec<_>>()
    };
    let mut parts = parts;
    if parts.len() == 2 && parts[1].ends_with(".git") {
        parts[1] = parts[1][..parts[1].len() - 4].to_owned();
    }
    if parts.len() != 2
        || parts.iter().any(|part| {
            part.is_empty()
                || part.len() > 100
                || matches!(part.as_str(), "." | "..")
                || !part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        })
        || !parts[0]
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_alphanumeric())
    {
        return Err(CoreError::Github(
            "enter owner/repo or a GitHub repository URL".into(),
        ));
    }
    Ok(parts.join("/"))
}

pub fn compare(current: &str, tag: &str) -> &'static str {
    fn normalize(value: &str) -> &str {
        let value = value.trim();
        paths::without_package_suffix(value.strip_prefix(['v', 'V']).unwrap_or(value))
    }

    match (
        semver::Version::parse(normalize(current)),
        semver::Version::parse(normalize(tag)),
    ) {
        (Ok(current), Ok(tag)) if tag > current => "newer",
        (Ok(current), Ok(tag)) if tag == current => "same",
        (Ok(_), Ok(_)) => "older",
        _ if normalize(current) == normalize(tag) => "same",
        _ => "manual",
    }
}

fn related_extension_repository(name: &str, repository: &str) -> bool {
    if super::web_sources::website(repository) {
        return false;
    }
    let basename = repository
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .rsplit('/')
        .next()
        .unwrap_or_default();
    super::paths::distinct_mod_extension(name, basename)
}

pub(super) fn supported(name: &str) -> bool {
    !super::platform::linux_asset(name)
        && matches!(
            Path::new(name)
                .extension()
                .and_then(|ext| ext.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("zip" | "vmod" | "7z" | "rar" | "asi" | "dll")
        )
}

fn github_host(url: &Url) -> bool {
    url.scheme() == "https"
        && matches!(
            url.host_str(),
            Some(
                "github.com"
                    | "www.github.com"
                    | "api.github.com"
                    | "objects.githubusercontent.com"
                    | "release-assets.githubusercontent.com"
                    | "github-releases.githubusercontent.com"
            )
        )
}

fn checked(response: Response) -> Result<Response, CoreError> {
    if response.status().is_success() {
        return Ok(response);
    }
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err(CoreError::Github(
            "GitHub rejected the token; check GITHUB_TOKEN".into(),
        ));
    }
    if status == reqwest::StatusCode::FORBIDDEN
        && response
            .headers()
            .get("x-ratelimit-remaining")
            .and_then(|value| value.to_str().ok())
            == Some("0")
    {
        return Err(CoreError::Github(
            "GitHub API rate limit reached; try later or configure GITHUB_TOKEN".into(),
        ));
    }
    Err(CoreError::Github(format!("GitHub returned HTTP {status}")))
}

fn github(error: impl std::fmt::Display) -> CoreError {
    CoreError::Github(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_mod_assets_are_supported_alongside_archives() {
        assert!(supported("mod.ASI"));
        assert!(supported("mod.dll"));
        assert!(supported("mod.zip"));
        assert!(!supported("notes.txt"));
    }

    #[test]
    fn rejects_related_extension_repositories_for_base_mods() {
        assert!(related_extension_repository(
            "Fair Races",
            "devilflippy/FairRacesAuto"
        ));
        assert!(related_extension_repository(
            "Fair Races",
            "https://github.com/devilflippy/FairRacesAuto"
        ));
        assert!(!related_extension_repository(
            "Fair Races Auto",
            "devilflippy/FairRacesAuto"
        ));
        assert!(!related_extension_repository(
            "Fair Races",
            "har0x/FairRaces"
        ));
        assert!(!related_extension_repository(
            "Fair Races",
            "https://libertycity.net/files/gta-6/250733-fair-races.html"
        ));
    }

    #[test]
    fn validates_repository_urls_and_semver_comparison() {
        assert_eq!(normalize_repository("owner/repo").unwrap(), "owner/repo");
        assert_eq!(
            normalize_repository("https://github.com/owner/repo/").unwrap(),
            "owner/repo"
        );
        assert!(normalize_repository("https://example.com/owner/repo").is_err());
        assert!(normalize_repository("owner/repo/extra").is_err());
        assert_eq!(compare("1.0.0", "v1.1.0"), "newer");
        assert_eq!(compare("v1.0.0", "1.0.0"), "same");
        assert_eq!(compare("2.0.0", "v1.0.0"), "older");
        assert_eq!(compare("release-one", "release-two"), "manual");
        assert_eq!(compare("release-one", "vrelease-one"), "same");
        assert_eq!(compare("4.0.0-VISE", "v4.0.0"), "same");
        assert_eq!(compare("4.0.0-rc2-VISE", "v4.0.0-rc2"), "same");
        assert_eq!(compare("4.0.0-rc2", "v4.0.0"), "newer");
        assert_eq!(compare("4.0.0-VISE", "v4.0.1"), "newer");
        assert_eq!(compare("4.0.0-VISE", "v4.0.0-rc2"), "older");
        assert_eq!(
            normalize_repository("https://github.com/ILemonsU/AirPods-Max-VI/releases").unwrap(),
            "ILemonsU/AirPods-Max-VI"
        );
        assert_eq!(
            normalize_repository("https://github.com/ILemonsU/AirPods-Max-VI?ref=gtamods").unwrap(),
            "ILemonsU/AirPods-Max-VI"
        );
        assert_eq!(
            normalize_repository(
                "https://github.com/ILemonsU/AirPods-Max-VI/releases/tag/v4.0.0?ref=gtamods#assets"
            )
            .unwrap(),
            "ILemonsU/AirPods-Max-VI"
        );
    }

    #[test]
    fn persists_failed_and_successful_update_checks_for_linked_mods() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(super::super::catalog::catalog_path(root.path()));
        let connection = catalog.connect().unwrap();
        connection.execute("INSERT INTO mods (id,name,source_type,repository) VALUES ('sample','Sample','folder','owner/repo')", []).unwrap();
        connection.execute("INSERT INTO mod_versions (mod_id,version,payload_path) VALUES ('sample','1.0.0','sample')", []).unwrap();
        let mut server = mockito::Server::new();
        let failure = server
            .mock("GET", "/repos/owner/repo/releases/latest")
            .with_status(500)
            .create();
        let client = GithubClient::with_base(&format!("{}/", server.url()), None).unwrap();
        assert!(catalog.check_mod_updates("sample".into(), &client).is_err());
        assert!(
            catalog.update_checks().unwrap()["sample"]
                .error
                .as_deref()
                .unwrap()
                .contains("500")
        );
        failure.assert();
        let success = server.mock("GET", "/repos/owner/repo/releases/latest").with_status(200).with_header("content-type", "application/json").with_body(r#"{"tag_name":"v1.0.0","html_url":"https://github.com/owner/repo/releases/tag/v1.0.0","prerelease":false,"assets":[]}"#).create();
        assert_eq!(
            catalog
                .check_mod_updates("sample".into(), &client)
                .unwrap()
                .comparison,
            "same"
        );
        assert!(catalog.update_checks().unwrap()["sample"].error.is_none());
        success.assert();
    }

    #[test]
    fn lists_stable_releases_and_only_includes_prereleases_when_requested() {
        let mut server = mockito::Server::new();
        let mock = server.mock("GET", "/repos/owner/repo/releases?per_page=30").with_status(200).with_header("content-type", "application/json").with_body(r#"[{"tag_name":"v2.0.0","html_url":"https://github.com/owner/repo/releases/tag/v2.0.0","prerelease":false,"assets":[]},{"tag_name":"v2.1.0-rc.1","html_url":"https://github.com/owner/repo/releases/tag/v2.1.0-rc.1","prerelease":true,"assets":[]},{"tag_name":"v3.0.0","html_url":"https://github.com/owner/repo/releases/tag/v3.0.0","prerelease":false,"draft":true,"assets":[]}]"#).expect(2).create();
        let client = GithubClient::with_base(&format!("{}/", server.url()), None).unwrap();
        assert_eq!(client.releases("owner/repo", false).unwrap().len(), 1);
        assert_eq!(client.releases("owner/repo", true).unwrap().len(), 2);
        mock.assert();
    }

    #[test]
    fn fetches_latest_stable_release_and_prefers_supported_assets() {
        let mut server = mockito::Server::new();
        let mock = server.mock("GET", "/repos/owner/repo/releases/latest").with_status(200).with_header("content-type", "application/json").with_body(r#"{"tag_name":"v1.2.0","name":"Release","html_url":"https://github.com/owner/repo/releases/tag/v1.2.0","prerelease":false,"assets":[{"id":1,"name":"notes.txt","browser_download_url":"https://github.com/owner/repo/releases/download/v1.2.0/notes.txt","size":10},{"id":2,"name":"mod.zip","browser_download_url":"https://github.com/owner/repo/releases/download/v1.2.0/mod.zip","size":20}]}"#).create();
        let client = GithubClient::with_base(&format!("{}/", server.url()), None).unwrap();
        let release = client.latest("owner/repo").unwrap().unwrap();
        assert_eq!(release.tag, "v1.2.0");
        assert_eq!(release.assets[0].name, "mod.zip");
        assert!(release.assets[0].supported);
        assert!(!release.assets[1].supported);
        mock.assert();
    }

    #[test]
    fn linux_assets_are_hidden_and_latest_falls_back_to_a_windows_release() {
        let mut server = mockito::Server::new();
        let latest=server.mock("GET","/repos/owner/repo/releases/latest").with_status(200).with_header("content-type","application/json").with_body(r#"{"tag_name":"v2.0.0","name":"Linux-only build","html_url":"https://github.com/owner/repo/releases/tag/v2.0.0","prerelease":false,"assets":[{"id":1,"name":"mod.zip","browser_download_url":"https://github.com/owner/repo/releases/download/v2.0.0/mod.zip","size":10}]}"#).create();
        let releases=server.mock("GET","/repos/owner/repo/releases?per_page=30").with_status(200).with_header("content-type","application/json").with_body(r#"[{"tag_name":"v2.0.0","name":"Linux-only build","html_url":"https://github.com/owner/repo/releases/tag/v2.0.0","prerelease":false,"assets":[]},{"tag_name":"v1.0.0","name":"Windows","body":"Tested on Tequila and LMB.","html_url":"https://github.com/owner/repo/releases/tag/v1.0.0","prerelease":false,"assets":[{"id":2,"name":"mod-linux.zip","browser_download_url":"https://github.com/owner/repo/releases/download/v1.0.0/mod-linux.zip","size":10},{"id":3,"name":"mod-win64.zip","browser_download_url":"https://github.com/owner/repo/releases/download/v1.0.0/mod-win64.zip","size":10}]}]"#).create();
        let client = GithubClient::with_base(&format!("{}/", server.url()), None).unwrap();
        let release = client.latest("owner/repo").unwrap().unwrap();
        assert_eq!(release.tag, "v1.0.0");
        assert_eq!(release.runners, ["Tequila", "LMB"]);
        assert!(
            !release
                .assets
                .iter()
                .find(|asset| asset.name == "mod-linux.zip")
                .unwrap()
                .supported
        );
        assert!(
            release
                .assets
                .iter()
                .find(|asset| asset.name == "mod-win64.zip")
                .unwrap()
                .supported
        );
        latest.assert();
        releases.assert();
    }

    #[test]
    fn handles_no_stable_release_and_rejects_external_asset_hosts() {
        let mut server = mockito::Server::new();
        let missing = server
            .mock("GET", "/repos/owner/missing/releases/latest")
            .with_status(404)
            .create();
        let unsafe_asset = server.mock("GET", "/repos/owner/unsafe/releases/latest").with_status(200).with_header("content-type", "application/json").with_body(r#"{"tag_name":"v1","html_url":"https://github.com/owner/unsafe/releases/tag/v1","prerelease":false,"assets":[{"id":1,"name":"mod.zip","browser_download_url":"https://example.com/mod.zip","size":10}]}"#).create();
        let client = GithubClient::with_base(&format!("{}/", server.url()), None).unwrap();
        assert!(client.latest("owner/missing").unwrap().is_none());
        assert!(matches!(
            client.latest("owner/unsafe"),
            Err(CoreError::Github(_))
        ));
        missing.assert();
        unsafe_asset.assert();
    }

    #[test]
    fn downloads_supported_assets_to_a_temporary_folder() {
        let mut server = mockito::Server::new();
        let mock = server
            .mock("GET", "/repos/owner/repo/releases/assets/2")
            .with_status(200)
            .with_body(b"archive")
            .create();
        let root = tempfile::tempdir().unwrap();
        let client = GithubClient::with_base(&format!("{}/", server.url()), None).unwrap();
        let path = client
            .download("owner/repo", 2, "mod.zip", root.path())
            .unwrap();
        assert_eq!(fs::read(path).unwrap(), b"archive");
        assert!(
            client
                .download("owner/repo", 2, "../bad.zip", root.path())
                .is_err()
        );
        mock.assert();
    }

    #[test]
    fn failed_downloads_do_not_leave_empty_temporary_folders() {
        let mut server = mockito::Server::new();
        let mock = server
            .mock("GET", "/repos/owner/repo/releases/assets/3")
            .with_status(404)
            .create();
        let root = tempfile::tempdir().unwrap();
        let client = GithubClient::with_base(&format!("{}/", server.url()), None).unwrap();
        assert!(
            client
                .download("owner/repo", 3, "mod.zip", root.path())
                .is_err()
        );
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
        mock.assert();
    }

    #[test]
    fn links_mods_and_persists_checked_release_tags() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(crate::core::catalog::catalog_path(root.path()));
        let connection = catalog.connect().unwrap();
        connection
            .execute(
                "INSERT INTO mods (id,name,source_type) VALUES ('sample','Sample','folder')",
                [],
            )
            .unwrap();
        connection.execute("INSERT INTO mod_versions (mod_id,version,payload_path) VALUES ('sample','1.0.0','sample/1.0.0/payload')", []).unwrap();
        drop(connection);
        catalog
            .set_repository(
                "sample".into(),
                Some("https://github.com/owner/repo".into()),
            )
            .unwrap();
        let mut server = mockito::Server::new();
        let mock = server.mock("GET", "/repos/owner/repo/releases/latest").with_status(200).with_header("content-type", "application/json").with_body(r#"{"tag_name":"v1.1.0","html_url":"https://github.com/owner/repo/releases/tag/v1.1.0","prerelease":false,"assets":[]}"#).create();
        let client = GithubClient::with_base(&format!("{}/", server.url()), None).unwrap();
        let result = catalog.check_mod_updates("sample".into(), &client).unwrap();
        assert_eq!(result.comparison, "newer");
        let connection = catalog.connect().unwrap();
        let tag: String = connection
            .query_row("SELECT latest_tag FROM mods WHERE id='sample'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(tag, "v1.1.0");
        mock.assert();
    }

    #[test]
    fn remembers_updates_and_recomputes_against_current_versions() {
        let root = tempfile::tempdir().unwrap();
        let path = crate::core::catalog::catalog_path(root.path());
        let catalog = Catalog::new(path.clone());
        let connection = catalog.connect().unwrap();
        connection.execute("INSERT INTO mods (id,name,source_type,repository) VALUES ('sample','Sample','folder','owner/repo')", []).unwrap();
        connection.execute("INSERT INTO mod_versions (mod_id,version,payload_path) VALUES ('sample','1.0.0','sample')", []).unwrap();
        drop(connection);
        let mut server = mockito::Server::new();
        let mock = server.mock("GET", "/repos/owner/repo/releases/latest").with_status(200).with_header("content-type", "application/json").with_body(r#"{"tag_name":"v1.1.0","html_url":"https://github.com/owner/repo/releases/tag/v1.1.0","prerelease":false,"assets":[]}"#).create();
        let client = GithubClient::with_base(&format!("{}/", server.url()), None).unwrap();
        catalog.check_mod_updates("sample".into(), &client).unwrap();
        let reopened = Catalog::new(path);
        assert_eq!(
            reopened.cached_updates().unwrap()["sample"]
                .release
                .as_ref()
                .unwrap()
                .tag,
            "v1.1.0"
        );
        let connection = reopened.connect().unwrap();
        connection.execute("INSERT INTO deployments (profile_id,version_id,status) VALUES (1,(SELECT id FROM mod_versions WHERE mod_id='sample' AND version='1.0.0'),'enabled')", []).unwrap();
        connection.execute("INSERT INTO mod_versions (mod_id,version,payload_path) VALUES ('sample','1.1.0','sample-new')", []).unwrap();
        drop(connection);
        assert!(reopened.cached_updates().unwrap().is_empty());
        let mod_info = reopened.list_mods().unwrap().remove(0);
        assert_eq!(mod_info.version, "1.1.0");
        assert_eq!(mod_info.status, "staged");
        mock.assert();
    }

    #[test]
    fn disabled_mods_check_and_cache_available_updates() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(crate::core::catalog::catalog_path(root.path()));
        let connection = catalog.connect().unwrap();
        connection.execute("INSERT INTO mods (id,name,source_type,repository) VALUES ('sample','Sample','folder','owner/repo')", []).unwrap();
        connection.execute("INSERT INTO mod_versions (id,mod_id,version,payload_path) VALUES (1,'sample','1.0.0','sample/1.0.0/payload')", []).unwrap();
        connection
            .execute(
                "INSERT INTO deployments (profile_id,version_id,status) VALUES (1,1,'disabled')",
                [],
            )
            .unwrap();
        drop(connection);
        let mut server = mockito::Server::new();
        let mock = server.mock("GET", "/repos/owner/repo/releases/latest").with_status(200).with_header("content-type", "application/json").with_body(r#"{"tag_name":"v2.0.0","html_url":"https://github.com/owner/repo/releases/tag/v2.0.0","prerelease":false,"assets":[]}"#).expect(1).create();
        let releases = server.mock("GET","/repos/owner/repo/releases?per_page=30").with_status(200).with_header("content-type","application/json").with_body(r#"[{"tag_name":"v2.0.0","html_url":"https://github.com/owner/repo/releases/tag/v2.0.0","prerelease":false,"assets":[]}]"#).expect(1).create();
        let client = GithubClient::with_base(&format!("{}/", server.url()), None).unwrap();
        let result = catalog.check_mod_updates("sample".into(), &client).unwrap();
        assert_eq!(result.comparison, "newer");
        assert_eq!(
            catalog.cached_updates().unwrap()["sample"].comparison,
            "newer"
        );
        assert_eq!(
            catalog
                .mod_releases("sample".into(), false, &client)
                .unwrap()[0]
                .tag,
            "v2.0.0"
        );
        mock.assert();
        releases.assert();
    }

    #[test]
    fn manual_sources_do_not_reuse_cached_vise_releases() {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(crate::core::catalog::catalog_path(root.path()));
        let connection = catalog.connect().unwrap();
        connection.execute("INSERT INTO mods (id,name,source_type,source_url) VALUES ('sample','Sample','archive','https://gta6-mods.fr/en/example/')", []).unwrap();
        connection.execute("INSERT INTO mod_versions (mod_id,version,payload_path) VALUES ('sample','1','sample')", []).unwrap();
        let release = Release {
            tag: "v9".into(),
            name: "VISE".into(),
            url: "https://github.com/letilav0/VISE".into(),
            assets: vec![],
            prerelease: false,
            repository: None,
            runners: Vec::new(),
            linux_only: false,
        };
        connection.execute("INSERT INTO update_cache (mod_id,repository,release_json,comparison) VALUES ('sample','letilav0/VISE',?1,'newer')", [serde_json::to_string(&release).unwrap()]).unwrap();
        drop(connection);
        assert!(catalog.cached_updates().unwrap().is_empty());
    }
}
