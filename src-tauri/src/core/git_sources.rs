use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::blocking::{Client, Response};
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_LENGTH, LOCATION, USER_AGENT};
use reqwest::redirect::Policy;
use serde::Deserialize;
use url::Url;
use uuid::Uuid;

use super::error::CoreError;
use super::github::{AGENT, GitProvider, GithubClient, Release, ReleaseAsset};
use super::paths;

const MAX_DOWNLOAD: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Provider {
    GitHub,
    GitLab,
    Gitea,
    Forgejo,
    Unknown,
}

#[derive(Clone, Debug)]
struct Repository {
    provider: Provider,
    host: String,
    project: String,
    base: Url,
}

pub struct GitClient {
    github: GithubClient,
    client: Client,
}

impl GitClient {
    pub fn new() -> Result<Self, CoreError> {
        let client = Client::builder()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(source_error)?;
        Ok(Self {
            github: GithubClient::new()?,
            client,
        })
    }

    fn latest_source(&self, repository: &Repository) -> Result<Option<Release>, CoreError> {
        let mut releases = self.source_releases(repository, false)?.into_iter();
        let first = releases.next();
        if first.as_ref().is_some_and(|release| release.linux_only) {
            return Ok(releases.find(|release| !release.linux_only).or(first));
        }
        Ok(first)
    }

    fn source_releases(
        &self,
        repository: &Repository,
        include_prereleases: bool,
    ) -> Result<Vec<Release>, CoreError> {
        let url = match repository.provider {
            Provider::GitLab => repository
                .base
                .join(&format!(
                    "api/v4/projects/{}/releases?per_page=20",
                    encoded(&repository.project)
                ))
                .map_err(source_error)?,
            Provider::Gitea | Provider::Forgejo => repository
                .base
                .join(&format!(
                    "api/v1/repos/{}/releases?limit=20",
                    repository.project
                ))
                .map_err(source_error)?,
            Provider::GitHub | Provider::Unknown => unreachable!(),
        };
        let response = self.request(repository, url, false)?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(Vec::new());
        }
        let response = checked(response)?;
        let releases: Vec<ApiRelease> = response.json().map_err(source_error)?;
        releases
            .into_iter()
            .filter(|release| {
                include_prereleases
                    || (!release.prerelease.unwrap_or(false)
                        && !release.upcoming_release.unwrap_or(false))
            })
            .map(|release| self.source_release(repository, release))
            .collect()
    }

    fn source_release(
        &self,
        repository: &Repository,
        release: ApiRelease,
    ) -> Result<Release, CoreError> {
        let release_url = release
            .html_url
            .or_else(|| {
                release
                    .links
                    .as_ref()
                    .and_then(|links| links.self_url.clone())
            })
            .unwrap_or_else(|| repository.base.to_string());
        let release_url = Url::parse(&release_url).map_err(source_error)?;
        if !same_origin(&repository.base, &release_url) {
            return Err(source_error(
                "release page URL is not hosted by the selected Git server",
            ));
        }
        let mut assets = Vec::new();
        if let Some(links) = release.assets.as_ref().and_then(|assets| assets.links()) {
            for link in links {
                let url = link
                    .direct_asset_url
                    .as_ref()
                    .or(link.url.as_ref())
                    .ok_or_else(|| source_error("GitLab asset has no download URL"))?;
                assets.push(asset(repository, link.id, link.name.clone(), url, 0)?);
            }
        }
        if let Some(attachments) = release
            .assets
            .as_ref()
            .and_then(|assets| assets.attachments())
        {
            for attachment in attachments {
                let url = attachment
                    .browser_download_url
                    .as_ref()
                    .ok_or_else(|| source_error("Git asset has no download URL"))?;
                assets.push(asset(
                    repository,
                    attachment.id,
                    attachment.name.clone(),
                    url,
                    attachment.size.unwrap_or(0),
                )?);
            }
        }
        assets.sort_by(|a, b| {
            b.supported
                .cmp(&a.supported)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        let text = format!(
            "{}\n{}",
            release.name.as_deref().unwrap_or_default(),
            release
                .description
                .as_deref()
                .or(release.body.as_deref())
                .unwrap_or_default()
        );
        let linux_only = super::platform::linux_only(&text)
            || (!assets.is_empty()
                && assets
                    .iter()
                    .all(|asset| super::platform::linux_asset(&asset.name)));
        Ok(Release {
            tag: release.tag_name,
            name: release.name.unwrap_or_default(),
            url: release_url.to_string(),
            assets,
            prerelease: release.prerelease.unwrap_or(false)
                || release.upcoming_release.unwrap_or(false),
            repository: None,
            runners: super::platform::runners(&text),
            linux_only,
        })
    }

    fn request(
        &self,
        repository: &Repository,
        mut url: Url,
        binary: bool,
    ) -> Result<Response, CoreError> {
        for _ in 0..6 {
            if !allowed(repository, &url) && (!binary || !allowed_asset_redirect(repository, &url))
            {
                return Err(source_error(
                    "refusing a download outside the selected Git server",
                ));
            }
            let mut request = self
                .client
                .get(url.clone())
                .header(USER_AGENT, AGENT)
                .header(ACCEPT, if binary { "*/*" } else { "application/json" });
            if same_origin(&repository.base, &url)
                && let Some(token) = token(repository.provider, &repository.host)
            {
                match repository.provider {
                    Provider::GitLab => {
                        request = request.header("PRIVATE-TOKEN", token);
                    }
                    Provider::Gitea | Provider::Forgejo => {
                        request = request.header(AUTHORIZATION, format!("token {token}"));
                    }
                    Provider::GitHub | Provider::Unknown => {}
                }
            }
            let response = request.send().map_err(source_error)?;
            if response.status().is_redirection() {
                let location = response
                    .headers()
                    .get(LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or_else(|| source_error("Git server redirect had no destination"))?;
                url = url.join(location).map_err(source_error)?;
                if !allowed(repository, &url)
                    && !(binary && allowed_asset_redirect(repository, &url))
                {
                    return Err(source_error(
                        "refusing a redirect outside the selected Git server",
                    ));
                }
                continue;
            }
            return Ok(response);
        }
        Err(source_error("too many Git server redirects"))
    }

    fn resolve(&self, repository: Repository) -> Result<Repository, CoreError> {
        if repository.provider != Provider::Unknown {
            return Ok(repository);
        }
        let mut last_error = None;
        let candidates = if repository.project.split('/').count() > 2 {
            [Provider::GitLab, Provider::Gitea]
        } else {
            [Provider::Gitea, Provider::GitLab]
        };
        for provider in candidates {
            let path = if provider == Provider::GitLab {
                "api/v4/version"
            } else {
                "api/v1/version"
            };
            let url = repository.base.join(path).map_err(source_error)?;
            let response = match self.request(&repository, url, false) {
                Ok(response) if response.status().is_success() => response,
                Ok(response) => {
                    last_error = Some(source_error(format!(
                        "{} returned {}",
                        repository.host,
                        response.status()
                    )));
                    continue;
                }
                Err(error) => {
                    last_error = Some(error);
                    continue;
                }
            };
            if let Ok(value) = response.json::<serde_json::Value>()
                && let Some(version) = value.get("version").and_then(|value| value.as_str())
            {
                let detected = if provider == Provider::Gitea
                    && version.to_ascii_lowercase().contains("forgejo")
                {
                    Provider::Forgejo
                } else {
                    provider
                };
                if detected != Provider::GitLab && repository.project.split('/').count() > 2 {
                    return Err(source_error(
                        "Gitea and Forgejo repository URLs must use owner/repo",
                    ));
                }
                return Ok(Repository {
                    provider: detected,
                    ..repository
                });
            }
        }
        Err(last_error.unwrap_or_else(|| {
            source_error(format!(
                "could not identify a GitLab, Gitea, or Forgejo API at {}",
                repository.host
            ))
        }))
    }
}

impl GitProvider for GitClient {
    fn latest(&self, repository: &str) -> Result<Option<Release>, CoreError> {
        let repository = self.resolve(parse(repository)?)?;
        if repository.provider == Provider::GitHub {
            return self.github.latest(&repository.project);
        }

        self.latest_source(&repository)
    }

    fn releases(
        &self,
        repository: &str,
        include_prereleases: bool,
    ) -> Result<Vec<Release>, CoreError> {
        let repository = self.resolve(parse(repository)?)?;
        if repository.provider == Provider::GitHub {
            return self
                .github
                .releases(&repository.project, include_prereleases);
        }
        self.source_releases(&repository, include_prereleases)
    }

    fn download(
        &self,
        repository: &str,
        asset_id: u64,
        filename: &str,
        directory: &Path,
    ) -> Result<PathBuf, CoreError> {
        let repository = self.resolve(parse(repository)?)?;
        if repository.provider == Provider::GitHub {
            return self
                .github
                .download(&repository.project, asset_id, filename, directory);
        }
        paths::component(filename)?;
        if !supported(filename) {
            return Err(source_error(
                "only .zip, .vmod, .7z, .rar, .asi and .dll assets can be staged",
            ));
        }
        let releases = self.source_releases(&repository, true)?;
        let asset = releases
            .iter()
            .flat_map(|release| &release.assets)
            .find(|asset| asset.id == asset_id && asset.name == filename)
            .ok_or_else(|| source_error("release asset not found"))?;
        if !asset.supported {
            return Err(source_error(
                asset
                    .reason
                    .clone()
                    .unwrap_or_else(|| "asset is not supported".into()),
            ));
        }
        let url = Url::parse(&asset.url).map_err(source_error)?;
        let response = checked(self.request(&repository, url, true)?)?;
        let expected = response
            .headers()
            .get(CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok());
        if expected.is_some_and(|size| size > MAX_DOWNLOAD) {
            return Err(source_error("download exceeds the 2 GB limit"));
        }
        fs::create_dir_all(directory)?;
        let target = directory.join(Uuid::new_v4().to_string()).join(filename);
        fs::create_dir_all(
            target
                .parent()
                .ok_or_else(|| source_error("invalid download folder"))?,
        )?;
        let mut file = File::create_new(&target)?;
        let mut reader = response.take(MAX_DOWNLOAD + 1);
        let result = std::io::copy(&mut reader, &mut file)
            .map_err(CoreError::from)
            .and_then(|size| {
                if size > MAX_DOWNLOAD {
                    Err(source_error("download exceeds the 2 GB limit"))
                } else if expected.is_some_and(|expected| expected != size) {
                    Err(source_error(
                        "download size did not match the response length",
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
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    name: Option<String>,
    html_url: Option<String>,
    prerelease: Option<bool>,
    upcoming_release: Option<bool>,
    assets: Option<ApiAssets>,
    #[serde(rename = "_links")]
    links: Option<ApiLinks>,
    description: Option<String>,
    body: Option<String>,
}

#[derive(Deserialize)]
struct ApiLinks {
    #[serde(rename = "self")]
    self_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ApiAssets {
    GitLab { links: Option<Vec<GitLabAsset>> },
    Gitea(Vec<GiteaAsset>),
}

impl ApiAssets {
    fn links(&self) -> Option<&Vec<GitLabAsset>> {
        match self {
            Self::GitLab { links } => links.as_ref(),
            _ => None,
        }
    }
    fn attachments(&self) -> Option<&Vec<GiteaAsset>> {
        match self {
            Self::Gitea(assets) => Some(assets),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
struct GitLabAsset {
    id: u64,
    name: String,
    url: Option<String>,
    direct_asset_url: Option<String>,
}

#[derive(Deserialize)]
struct GiteaAsset {
    id: u64,
    name: String,
    browser_download_url: Option<String>,
    size: Option<u64>,
}

fn asset(
    repository: &Repository,
    id: u64,
    name: String,
    url: &str,
    size: u64,
) -> Result<ReleaseAsset, CoreError> {
    let url = Url::parse(url).map_err(source_error)?;
    let hosted = allowed(repository, &url);
    let format = supported(&name);
    let reason = if !hosted {
        Some("External asset host is not supported".into())
    } else if super::platform::linux_asset(&name) {
        Some("Linux-only asset; Moonpool runs on Windows".into())
    } else if !format {
        Some("Unsupported format; .zip, .vmod, .7z, .rar, .asi and .dll are supported".into())
    } else {
        None
    };
    Ok(ReleaseAsset {
        id,
        name,
        url: url.to_string(),
        size,
        supported: hosted && format,
        reason,
    })
}

pub fn normalize_repository(value: &str) -> Result<String, CoreError> {
    let repository = parse(value)?;
    if repository.provider == Provider::GitHub {
        return Ok(repository.project);
    }
    if repository.provider == Provider::Unknown {
        return Ok(format!("{}{}", repository.base, repository.project));
    }
    let prefix = match repository.provider {
        Provider::GitLab => "gitlab+",
        Provider::Gitea => "gitea+",
        Provider::Forgejo => "forgejo+",
        Provider::GitHub | Provider::Unknown => "",
    };
    let explicit = value.starts_with(prefix);
    if explicit
        || !matches!(
            repository.host.as_str(),
            "gitlab.com" | "codeberg.org" | "gitea.com"
        )
    {
        Ok(format!("{prefix}{}{}", repository.base, repository.project))
    } else {
        Ok(format!("{}{}", repository.base, repository.project))
    }
}

pub fn repository_from_source(value: &str) -> Option<String> {
    let value = value.trim();
    let url = Url::parse(value).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    if !matches!(
        host.as_str(),
        "github.com"
            | "www.github.com"
            | "gitlab.com"
            | "codeberg.org"
            | "gitea.com"
            | "git.gtahub.st"
    ) && !host.starts_with("gitlab.")
        && !host.starts_with("gitea.")
        && !host.starts_with("forgejo.")
    {
        return None;
    }
    if url.scheme() != "https" {
        return None;
    }
    normalize_repository(value).ok()
}

fn parse(value: &str) -> Result<Repository, CoreError> {
    let value = value.trim();
    let with_scheme = if !value.contains("://")
        && value.split('/').count() > 2
        && value.split('/').next().is_some_and(|host| {
            host.contains('.')
                && host != "."
                && host != ".."
                && host.chars().all(|character| {
                    character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | ':')
                })
        }) {
        format!("https://{value}")
    } else {
        value.to_owned()
    };
    let value = with_scheme.as_str();
    if !value.contains("://")
        && !value.starts_with("gitlab+")
        && !value.starts_with("gitea+")
        && !value.starts_with("forgejo+")
    {
        return Ok(Repository {
            provider: Provider::GitHub,
            host: "github.com".into(),
            project: super::github::normalize_repository(value)?,
            base: Url::parse("https://github.com/").map_err(source_error)?,
        });
    }
    let (explicit, value) = if let Some(value) = value.strip_prefix("gitlab+") {
        (Some(Provider::GitLab), value)
    } else if let Some(value) = value.strip_prefix("gitea+") {
        (Some(Provider::Gitea), value)
    } else if let Some(value) = value.strip_prefix("forgejo+") {
        (Some(Provider::Forgejo), value)
    } else {
        (None, value)
    };
    let url = Url::parse(value).map_err(source_error)?;
    if (url.scheme() != "https"
        && !(url.scheme() == "http" && matches!(url.host_str(), Some("127.0.0.1" | "localhost"))))
        || url.username() != ""
        || url.password().is_some()
    {
        return Err(source_error(
            "enter an HTTPS Git repository URL without credentials",
        ));
    }
    let host = url
        .host_str()
        .ok_or_else(|| source_error("Git repository URL has no host"))?
        .to_ascii_lowercase();
    let provider = explicit.unwrap_or_else(|| {
        if matches!(host.as_str(), "github.com" | "www.github.com") {
            Provider::GitHub
        } else if host == "gitlab.com" || host.starts_with("gitlab.") || host.contains(".gitlab.") {
            Provider::GitLab
        } else if host == "codeberg.org" || host.starts_with("forgejo.") {
            Provider::Forgejo
        } else if host.starts_with("gitea.") {
            Provider::Gitea
        } else {
            Provider::Unknown
        }
    });
    if provider == Provider::GitHub {
        return Ok(Repository {
            provider,
            host,
            project: super::github::normalize_repository(value)?,
            base: Url::parse("https://github.com/").map_err(source_error)?,
        });
    }
    let mut project = url.path().trim_matches('/').to_owned();
    if (provider == Provider::GitLab || provider == Provider::Unknown)
        && let Some(index) = project.find("/-/")
    {
        project.truncate(index);
    }
    if matches!(provider, Provider::Gitea | Provider::Forgejo)
        && let Some(index) = project.match_indices('/').nth(1).map(|(index, _)| index)
        && matches!(
            project[index + 1..].split('/').next(),
            Some(
                "releases"
                    | "issues"
                    | "pulls"
                    | "actions"
                    | "wiki"
                    | "src"
                    | "commits"
                    | "tags"
                    | "compare"
            )
        )
    {
        project.truncate(index);
    }
    if project.ends_with(".git") {
        project.truncate(project.len() - 4);
    }
    let parts = project.split('/').collect::<Vec<_>>();
    if parts.len() < 2
        || parts.iter().any(|part| {
            part.is_empty()
                || matches!(*part, "." | "..")
                || !part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        })
    {
        return Err(source_error(
            "Git repository URL must include its owner and project path",
        ));
    }
    if provider != Provider::GitLab && provider != Provider::Unknown && parts.len() != 2 {
        return Err(source_error(
            "Gitea and Forgejo repository URLs must use owner/repo",
        ));
    }
    let mut base = url.clone();
    base.set_path("/");
    base.set_query(None);
    base.set_fragment(None);
    Ok(Repository {
        provider,
        host,
        project,
        base,
    })
}

fn encoded(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}
fn supported(name: &str) -> bool {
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
fn token(provider: Provider, host: &str) -> Option<String> {
    if provider == Provider::Unknown {
        return None;
    }
    let name = match provider {
        Provider::GitLab => "GITLAB_TOKEN",
        Provider::Gitea => "GITEA_TOKEN",
        Provider::Forgejo => "FORGEJO_TOKEN",
        Provider::GitHub | Provider::Unknown => "GITHUB_TOKEN",
    };
    let public = matches!(
        (provider, host),
        (Provider::GitLab, "gitlab.com")
            | (Provider::Gitea, "gitea.com")
            | (Provider::Forgejo, "codeberg.org")
    );
    let suffix = host
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect::<String>();
    let host_token = std::env::var(format!("{name}_{suffix}"))
        .ok()
        .filter(|token| !token.trim().is_empty())
        .or_else(|| {
            if public {
                std::env::var(name)
                    .ok()
                    .filter(|token| !token.trim().is_empty())
            } else {
                None
            }
        });
    if host == "codeberg.org" {
        host_token.or_else(|| {
            std::env::var("CODEBERG_TOKEN")
                .ok()
                .filter(|token| !token.trim().is_empty())
        })
    } else {
        host_token.or_else(|| {
            if matches!(provider, Provider::Gitea | Provider::Forgejo) {
                let alternate = if provider == Provider::Gitea {
                    "FORGEJO"
                } else {
                    "GITEA"
                };
                std::env::var(format!("{alternate}_TOKEN_{suffix}"))
                    .ok()
                    .filter(|token| !token.trim().is_empty())
            } else {
                None
            }
        })
    }
}
fn allowed(repository: &Repository, url: &Url) -> bool {
    if url.scheme() != "https"
        && !(url.scheme() == "http"
            && matches!(repository.host.as_str(), "127.0.0.1" | "localhost"))
    {
        return false;
    }
    if same_origin(&repository.base, url) {
        return true;
    }
    repository.provider == Provider::GitLab
        && repository.host == "gitlab.com"
        && url.host_str() == Some("storage.googleapis.com")
        && url.path().to_ascii_lowercase().contains("gitlab")
}

fn allowed_asset_redirect(repository: &Repository, url: &Url) -> bool {
    if repository.host != "git.gtahub.st"
        || url.scheme() != "https"
        || url.host_str() != Some("lucia.st")
        || url.port().is_some()
        || url.username() != ""
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return false;
    }
    let parts = url.path().trim_matches('/').split('/').collect::<Vec<_>>();
    repository.project.split('/').count() == 2
        && parts.len() == 6
        && parts[0] == "git"
        && parts[1].eq_ignore_ascii_case(repository.project.split('/').next().unwrap_or_default())
        && parts[2].eq_ignore_ascii_case(repository.project.split('/').nth(1).unwrap_or_default())
        && parts[3..].iter().all(|part| !part.is_empty())
        && parts[4].bytes().all(|byte| byte.is_ascii_digit())
}

fn same_origin(base: &Url, url: &Url) -> bool {
    base.scheme() == url.scheme()
        && base.host_str() == url.host_str()
        && base.port_or_known_default() == url.port_or_known_default()
}
fn checked(response: Response) -> Result<Response, CoreError> {
    if response.status().is_success() {
        return Ok(response);
    }
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(source_error(format!(
            "Git server returned HTTP {status}; check repository access or its token"
        )));
    }
    Err(source_error(format!("Git server returned HTTP {status}")))
}
fn source_error(error: impl std::fmt::Display) -> CoreError {
    CoreError::Github(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gitlab_subgroups_and_explicit_self_hosted_providers() {
        assert_eq!(
            normalize_repository("https://gitlab.com/Owner/sample-mod").unwrap(),
            "https://gitlab.com/Owner/sample-mod"
        );
        assert_eq!(
            normalize_repository("gitlab+https://git.example.com/group/sub/project").unwrap(),
            "gitlab+https://git.example.com/group/sub/project"
        );
        assert_eq!(
            normalize_repository("https://codeberg.org/owner/repo").unwrap(),
            "https://codeberg.org/owner/repo"
        );
        assert_eq!(
            normalize_repository("https://example.com/owner/repo").unwrap(),
            "https://example.com/owner/repo"
        );
        assert_eq!(
            normalize_repository("git.example.com/owner/repo").unwrap(),
            "https://git.example.com/owner/repo"
        );
        assert_eq!(
            normalize_repository("github.com/owner/repo").unwrap(),
            "owner/repo"
        );
    }

    #[test]
    fn auto_detects_unknown_git_hosts_without_provider_prefixes() {
        let mut server = mockito::Server::new();
        let gitea = server
            .mock("GET", "/api/v1/version")
            .with_status(404)
            .create();
        let gitlab = server
            .mock("GET", "/api/v4/version")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(r#"{"version":"17.0.0","revision":"abc"}"#)
            .create();
        let releases = server
            .mock("GET", "/api/v4/projects/owner%2Frepo/releases?per_page=20")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body("[]")
            .create();
        let client = GitClient::new().unwrap();
        let repository = format!("{}/owner/repo", server.url());
        assert!(client.latest(&repository).unwrap().is_none());
        gitea.assert();
        gitlab.assert();
        releases.assert();
    }

    #[test]
    fn allows_only_gtahub_asset_redirects_for_the_selected_repository() {
        let repository = parse("https://git.gtahub.st/Owner/sample-mod").unwrap();
        let asset =
            Url::parse("https://lucia.st/git/Owner/sample-mod/v0.1.1/20151/Sample-0.1.1.zip")
                .unwrap();
        assert!(allowed_asset_redirect(&repository, &asset));
        assert!(!allowed(&repository, &asset));
        for invalid in [
            "https://other.example/git/Owner/sample-mod/v0.1.1/20151/Sample-0.1.1.zip",
            "http://lucia.st/git/Owner/sample-mod/v0.1.1/20151/Sample-0.1.1.zip",
            "https://lucia.st/git/Other/sample-mod/v0.1.1/20151/Sample-0.1.1.zip",
            "https://lucia.st/git/Owner/other/v0.1.1/20151/Sample-0.1.1.zip",
            "https://lucia.st/git/Owner/sample-mod/v0.1.1/not-an-id/Sample-0.1.1.zip",
            "https://lucia.st/git/Owner/sample-mod/v0.1.1/20151/Sample-0.1.1.zip?token=secret",
        ] {
            assert!(
                !allowed_asset_redirect(&repository, &Url::parse(invalid).unwrap()),
                "{invalid}"
            );
        }
        let other = parse("https://git.example.com/Owner/sample-mod").unwrap();
        assert!(!allowed_asset_redirect(&other, &asset));
    }

    #[test]
    fn refuses_unrecognized_external_asset_redirects() {
        let mut server = mockito::Server::new();
        let redirect = server
            .mock("GET", "/asset.zip")
            .with_status(302)
            .with_header("location", "https://untrusted.example/asset.zip")
            .create();
        let base = Url::parse(&format!("{}/", server.url())).unwrap();
        let repository = Repository {
            provider: Provider::Gitea,
            host: base.host_str().unwrap().into(),
            project: "owner/repo".into(),
            base: base.clone(),
        };
        let client = GitClient::new().unwrap();
        let error = client
            .request(&repository, base.join("asset.zip").unwrap(), true)
            .err()
            .unwrap();
        assert!(error.to_string().contains("refusing a redirect outside"));
        redirect.assert();
    }

    #[test]
    fn reads_gitlab_releases_and_keeps_external_assets_unavailable() {
        let mut server = mockito::Server::new();
        let body = format!(
            r#"[{{"tag_name":"v1.1.0","name":"Release","upcoming_release":false,"_links":{{"self":"{}/group/sub/repo/-/releases/v1.1.0"}},"assets":{{"links":[{{"id":12,"name":"mod.zip","url":"{}/asset.zip"}},{{"id":13,"name":"external.zip","url":"https://example.com/external.zip"}}]}}}}]"#,
            server.url(),
            server.url()
        );
        let mock = server
            .mock(
                "GET",
                "/api/v4/projects/group%2Fsub%2Frepo/releases?per_page=20",
            )
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(body)
            .create();
        let base = Url::parse(&format!("{}/", server.url())).unwrap();
        let repository = Repository {
            provider: Provider::GitLab,
            host: base.host_str().unwrap().into(),
            project: "group/sub/repo".into(),
            base,
        };
        let client = GitClient::new().unwrap();
        let release = client.latest_source(&repository).unwrap().unwrap();
        assert_eq!(release.tag, "v1.1.0");
        assert!(
            release
                .assets
                .iter()
                .find(|asset| asset.id == 12)
                .unwrap()
                .supported
        );
        assert!(
            !release
                .assets
                .iter()
                .find(|asset| asset.id == 13)
                .unwrap()
                .supported
        );
        mock.assert();
    }

    #[test]
    fn reads_gitea_release_attachments() {
        let mut server = mockito::Server::new();
        let body = format!(
            r#"[{{"tag_name":"v2.0.0","name":"Release","html_url":"{}/owner/repo/releases/tag/v2.0.0","prerelease":false,"assets":[{{"id":7,"name":"mod.zip","browser_download_url":"{}/asset.zip","size":42}}]}}]"#,
            server.url(),
            server.url()
        );
        let mock = server
            .mock("GET", "/api/v1/repos/owner/repo/releases?limit=20")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(body)
            .create();
        let base = Url::parse(&format!("{}/", server.url())).unwrap();
        let repository = Repository {
            provider: Provider::Gitea,
            host: base.host_str().unwrap().into(),
            project: "owner/repo".into(),
            base,
        };
        let client = GitClient::new().unwrap();
        let release = client.latest_source(&repository).unwrap().unwrap();
        assert_eq!(release.assets[0].id, 7);
        assert_eq!(release.assets[0].size, 42);
        mock.assert();
    }

    #[test]
    fn downloads_gitlab_release_assets_from_the_selected_origin() {
        let mut server = mockito::Server::new();
        let body = format!(
            r#"[{{"tag_name":"v1","_links":{{"self":"{}/group/repo/-/releases/v1"}},"assets":{{"links":[{{"id":9,"name":"mod.zip","url":"{}/asset.zip"}}]}}}}]"#,
            server.url(),
            server.url()
        );
        let release = server
            .mock("GET", "/api/v4/projects/group%2Frepo/releases?per_page=20")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(body)
            .create();
        let asset = server
            .mock("GET", "/asset.zip")
            .with_status(200)
            .with_body(b"archive")
            .create();
        let base = Url::parse(&format!("{}/", server.url())).unwrap();
        let repository = Repository {
            provider: Provider::GitLab,
            host: base.host_str().unwrap().into(),
            project: "group/repo".into(),
            base,
        };
        let root = tempfile::tempdir().unwrap();
        let client = GitClient::new().unwrap();
        let release_result = client.latest_source(&repository).unwrap().unwrap();
        assert_eq!(release_result.assets[0].id, 9);
        let url = Url::parse(&release_result.assets[0].url).unwrap();
        let response = checked(client.request(&repository, url, true).unwrap()).unwrap();
        assert_eq!(response.bytes().unwrap().as_ref(), b"archive");
        assert!(root.path().is_dir());
        release.assert();
        asset.assert();
    }

    #[test]
    fn downloads_an_asset_from_an_older_stable_release() {
        let mut server = mockito::Server::new();
        let body = format!(
            r#"[{{"tag_name":"v2","assets":{{"links":[]}}}},{{"tag_name":"v1","assets":{{"links":[{{"id":9,"name":"mod.zip","url":"{}/asset.zip"}}]}}}}]"#,
            server.url()
        );
        let releases = server
            .mock("GET", "/api/v4/projects/group%2Frepo/releases?per_page=20")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(body)
            .create();
        let asset = server
            .mock("GET", "/asset.zip")
            .with_status(200)
            .with_body(b"archive")
            .create();
        let root = tempfile::tempdir().unwrap();
        let repository = format!("gitlab+{}/group/repo", server.url());
        let path = GitClient::new()
            .unwrap()
            .download(&repository, 9, "mod.zip", root.path())
            .unwrap();
        assert_eq!(fs::read(path).unwrap(), b"archive");
        releases.assert();
        asset.assert();
    }
}
