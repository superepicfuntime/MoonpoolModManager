use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use reqwest::blocking::{Client, Response};
use reqwest::redirect::Policy;
use serde::Deserialize;
use serde_json::Value;
use url::Url;

use super::error::CoreError;
use super::github::{AGENT, Release, ReleaseAsset};
use super::paths;

const MAX_PAGE: u64 = 4 * 1024 * 1024;
const MAX_DOWNLOAD: u64 = 2 * 1024 * 1024 * 1024;
static GIT_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)https?://(?:www\.)?(?:github\.com|gitlab\.com|codeberg\.org|gitea\.com)/[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+(?:/[^\s)\]<>]*)?").unwrap()
});
static PAGE_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?is)<a\b([^>]+)>(.*?)</a>"#).unwrap());
static HREF: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)\bhref\s*=\s*["']([^"']+)["']"#).unwrap());
static HTML_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<[^>]+>").unwrap());
static VERSION_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[-_])v?(\d+\.\d+(?:\.\d+)?(?:[-+][0-9A-Za-z.-]+)?)(?:[-_.]|$)").unwrap()
});
static WEB_LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)https?://(?:www\.)?(?:vise\.website|gta6mods\.site|gta6-mods\.io|gta6modding\.net|gta6-mods\.fr|libertycity\.net)(?::\d+)?/[^\s<>\[\](){}"']+"#).unwrap()
});

pub struct WebSources {
    client: Client,
    data: RefCell<HashMap<String, Value>>,
    html: RefCell<HashMap<String, String>>,
}

#[derive(Deserialize)]
struct ViseMod {
    latest_version: String,
    title: Option<String>,
    download_url: Option<String>,
    latest_file_name: Option<String>,
    latest_file_size: Option<u64>,
    latest_sha256: Option<String>,
    description: Option<String>,
}
impl WebSources {
    pub fn new() -> Result<Self, CoreError> {
        Ok(Self {
            client: Client::builder()
                .user_agent(AGENT)
                .redirect(Policy::none())
                .timeout(Duration::from_secs(30))
                .build()
                .map_err(web)?,
            data: RefCell::new(HashMap::new()),
            html: RefCell::new(HashMap::new()),
        })
    }

    fn data(&self, url: &Url) -> Result<Value, CoreError> {
        let key = url.to_string();
        if let Some(value) = self.data.borrow().get(&key) {
            return Ok(value.clone());
        }
        let value: Value = self.get(url)?.json().map_err(web)?;
        self.data.borrow_mut().insert(key, value.clone());
        Ok(value)
    }

    pub fn page(&self, value: &str) -> Result<Release, CoreError> {
        let mut url = Url::parse(value).map_err(web)?;
        let host = url.host_str().unwrap_or("");
        if !matches!(
            host,
            "vise.website"
                | "www.vise.website"
                | "gta6modding.net"
                | "www.gta6modding.net"
                | "gta6-mods.fr"
                | "www.gta6-mods.fr"
                | "libertycity.net"
                | "www.libertycity.net"
                | "gta6mods.site"
                | "www.gta6mods.site"
                | "gta6-mods.io"
                | "www.gta6-mods.io"
        ) {
            return Err(web("unsupported mod website"));
        }
        if !host.contains("vise.website")
            && !host.contains("gta6mods.site")
            && !host.contains("gta6-mods.io")
            && !self.html.borrow().contains_key(&url.to_string())
        {
            let response = self.get(&url)?;
            let final_url = response.url().clone();
            if final_url.host_str() != url.host_str() && website(final_url.as_str()) {
                url = final_url;
            }
            if response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .unwrap_or("")
                .contains("html")
            {
                self.html
                    .borrow_mut()
                    .insert(url.to_string(), read(response)?);
            }
        }
        let host = url.host_str().unwrap_or("");
        if host.contains("vise.website") {
            let slug = url
                .path()
                .strip_prefix("/mod/")
                .and_then(|path| path.trim_end_matches('/').split('/').next())
                .filter(|slug| {
                    !slug.is_empty()
                        && slug
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                })
                .ok_or_else(|| web("enter a VISE mod page URL"))?;
            let api = url.join(&format!("/api/v1/mods/{slug}")).map_err(web)?;
            let data = self.data(&api)?;
            return vise_page(&url, data);
        }
        if host.contains("gta6mods.site") {
            let data = self.gta6mods_mod(&url)?;
            return gta6mods_page(&url, data);
        }
        if host.contains("gta6-mods.io") {
            let data = self.sixmods_mod(&url)?;
            return sixmods_page(&url, data);
        }
        let html = self.html(&url)?;
        parse_page(&url, &html)
    }

    pub fn git_repository(&self, value: &str) -> Result<Option<String>, CoreError> {
        resolve_git_repository(value, &mut Vec::new(), &|value| self.git_links(value))
    }

    fn git_links(&self, value: &str) -> Result<(Option<String>, Vec<String>), CoreError> {
        let mut url = Url::parse(value).map_err(web)?;
        let host = url.host_str().unwrap_or("");
        if !website(value) {
            return Ok((None, Vec::new()));
        }
        if !host.contains("vise.website")
            && !host.contains("gta6mods.site")
            && !host.contains("gta6-mods.io")
            && !self.html.borrow().contains_key(&url.to_string())
        {
            let response = self.get(&url)?;
            let final_url = response.url().clone();
            if final_url.host_str() != url.host_str() && website(final_url.as_str()) {
                url = final_url;
            }
            if response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .unwrap_or("")
                .contains("html")
            {
                self.html
                    .borrow_mut()
                    .insert(url.to_string(), read(response)?);
            }
        }
        let host = url.host_str().unwrap_or("");
        if host.contains("gta6mods.site") {
            let data = self.gta6mods_mod(&url)?;
            return Ok((gta6mods_git(&data), linked_websites(&data)));
        }
        if host.contains("gta6-mods.io") {
            let data = self.sixmods_mod(&url)?;
            return Ok((sixmods_git(&data), linked_websites(&data)));
        }
        if host.contains("vise.website") {
            let slug = url
                .path()
                .strip_prefix("/mod/")
                .and_then(|path| path.trim_end_matches('/').split('/').next())
                .filter(|slug| !slug.is_empty())
                .ok_or_else(|| web("invalid VISE mod URL"))?;
            let data = self.data(&url.join(&format!("/api/v1/mods/{slug}")).map_err(web)?)?;
            let data = data.get("mod").unwrap_or(&data);
            return Ok((vise_git(data), linked_websites(data)));
        }
        let html = self.html(&url)?;
        Ok((page_git(&html), Vec::new()))
    }

    fn gta6mods_mod(&self, url: &Url) -> Result<Value, CoreError> {
        let slug = url
            .path()
            .split('/')
            .skip_while(|part| *part != "mod")
            .nth(1)
            .ok_or_else(|| web("enter a GTA6Mods.site mod page URL"))?;
        let id = slug
            .split('-')
            .next()
            .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))
            .ok_or_else(|| web("invalid GTA6Mods.site mod URL"))?;
        let api = url.join(&format!("/api/mods/single/{id}")).map_err(web)?;
        let data = self.data(&api)?;
        data.get("mod")
            .cloned()
            .ok_or_else(|| web("GTA6Mods.site did not return mod data"))
    }

    fn sixmods_mod(&self, url: &Url) -> Result<Value, CoreError> {
        let slug = url
            .path()
            .strip_prefix("/mods/")
            .and_then(|path| path.trim_end_matches('/').split('/').next())
            .filter(|slug| {
                !slug.is_empty()
                    && slug
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            })
            .ok_or_else(|| web("enter a GTA6-Mods.io mod page URL"))?;
        let endpoint = url.join(&format!("/api/v1/mods/{slug}")).map_err(web)?;
        self.data(&endpoint)
    }

    pub fn download(
        &self,
        value: &str,
        filename: &str,
        directory: &Path,
    ) -> Result<PathBuf, CoreError> {
        let url = Url::parse(value).map_err(web)?;
        if !matches!(
            url.host_str(),
            Some(
                "vise.website"
                    | "www.vise.website"
                    | "gta6-mods.fr"
                    | "www.gta6-mods.fr"
                    | "libertycity.net"
                    | "www.libertycity.net"
                    | "files.libertycity.net"
                    | "gta6mods.site"
                    | "www.gta6mods.site"
                    | "cdn.gta6mods.site"
                    | "upload.gta6mods.site"
                    | "gta6-mods.io"
                    | "www.gta6-mods.io"
                    | "sixmods-files.02e17a084e23ec2f1deb69dd9ce0eae9.r2.cloudflarestorage.com"
            )
        ) {
            return Err(web("unsupported download host"));
        }
        self.download_inner(&url, filename, directory, 0)
    }

    pub fn gta6mods_download(&self, page: &str, directory: &Path) -> Result<PathBuf, CoreError> {
        let url = Url::parse(page).map_err(web)?;
        let id = url
            .path()
            .split('/')
            .skip_while(|part| *part != "mod")
            .nth(1)
            .and_then(|slug| slug.split('-').next())
            .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))
            .ok_or_else(|| web("invalid GTA6Mods.site mod URL"))?;
        let endpoint = url
            .join(&format!("/api/mods/{id}/download-token"))
            .map_err(web)?;
        let response = self
            .client
            .post(endpoint)
            .json(&serde_json::json!({}))
            .send()
            .map_err(web)?;
        if !response.status().is_success() {
            return Err(web(format!(
                "GTA6Mods.site download returned {}; download it in your browser and import the archive",
                response.status()
            )));
        }
        let data: Value = response.json().map_err(web)?;
        let target = data.get("url").and_then(Value::as_str).ok_or_else(|| web("GTA6Mods.site did not provide a download; download it in your browser and import the archive"))?;
        let target = url.join(target).map_err(web)?;
        if target.host_str() != url.host_str()
            && !matches!(
                target.host_str(),
                Some("cdn.gta6mods.site" | "upload.gta6mods.site")
            )
        {
            return Err(web(
                "GTA6Mods.site redirected to another host; download it in your browser and import the archive",
            ));
        }
        let filename = target
            .path()
            .rsplit('/')
            .next()
            .filter(|name| paths::component(name).is_ok() && super::github::supported(name))
            .unwrap_or("mod.zip");
        self.download_inner(&target, filename, directory, 0)
    }

    fn download_inner(
        &self,
        url: &Url,
        filename: &str,
        directory: &Path,
        depth: u8,
    ) -> Result<PathBuf, CoreError> {
        if depth >= 3 {
            return Err(web(
                "this site requires browser interaction; download it in your browser and import the archive",
            ));
        }
        let response = self.get(url)?;
        let content = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("");
        if content.contains("text/html") {
            let html = read(response)?;
            let direct = Regex::new(
                r#"(?i)(?:href|src|data-url)=["']([^"']+\.(?:zip|vmod|7z|rar)(?:\?[^"']*)?)["']"#,
            )
            .map_err(web)?;
            if let Some(found) = direct.captures(&html) {
                let next = url
                    .join(&decode(found.get(1).unwrap().as_str()))
                    .map_err(web)?;
                if next.host_str() != url.host_str()
                    && !matches!(next.host_str(), Some("files.libertycity.net"))
                {
                    return Err(web(
                        "the download redirects to another host; download it in your browser",
                    ));
                }
                if next != *url {
                    return self.download_inner(&next, filename, directory, depth + 1);
                }
            }
            return Err(web(
                "this site requires browser interaction or sign-in; download it in your browser and import the archive",
            ));
        }
        paths::component(filename)?;
        let path = directory
            .join(uuid::Uuid::new_v4().to_string())
            .join(filename);
        std::fs::create_dir_all(path.parent().unwrap())?;
        let mut file = std::fs::File::create_new(&path)?;
        let size = std::io::copy(&mut response.take(MAX_DOWNLOAD + 1), &mut file)?;
        if size > MAX_DOWNLOAD {
            std::fs::remove_file(&path)?;
            return Err(web("download exceeds the 2 GB limit"));
        }
        Ok(path)
    }

    fn get(&self, url: &Url) -> Result<Response, CoreError> {
        if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
            return Err(web("unsafe mod website URL"));
        }
        let mut current = url.clone();
        let mut redirected = false;
        for _ in 0..4 {
            let response = self.client.get(current.clone()).send().map_err(web)?;
            if response.status().is_redirection() {
                let next = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or_else(|| web("mod website returned a redirect without a destination"))?;
                let next = current.join(next).map_err(web)?;
                redirected = true;
                if (next.host_str() != url.host_str()
                    && !(website(url.as_str()) && website(next.as_str()))
                    && !(matches!(url.host_str(), Some("gta6-mods.io" | "www.gta6-mods.io"))
                        && next.host_str()
                            == Some(
                                "sixmods-files.02e17a084e23ec2f1deb69dd9ce0eae9.r2.cloudflarestorage.com",
                            )))
                    || next.scheme() != "https"
                    || !next.username().is_empty()
                    || next.password().is_some()
                {
                    return Err(web(
                        "the download redirects to another host; download it in your browser",
                    ));
                }
                if next == current {
                    return Err(web(
                        "this site requires browser interaction or sign-in; download it in your browser and import the archive",
                    ));
                }
                current = next;
                continue;
            }
            if !response.status().is_success() {
                if response.status() == reqwest::StatusCode::NOT_FOUND {
                    return Err(web(format!(
                        "{} returned 404 Not Found; check the mod page URL",
                        current
                    )));
                }
                if matches!(
                    response.status(),
                    reqwest::StatusCode::FORBIDDEN
                        | reqwest::StatusCode::TOO_MANY_REQUESTS
                        | reqwest::StatusCode::SERVICE_UNAVAILABLE
                ) {
                    return Err(web(format!(
                        "{} returned {}; this site may require browser interaction; check it manually",
                        current.host_str().unwrap_or("mod website"),
                        response.status()
                    )));
                }
                return Err(web(format!("mod website returned {}", response.status())));
            }
            if redirected {
                log::info!("mod source redirected: {} -> {}", url, current);
            }
            return Ok(response);
        }
        Err(web("mod website redirected too many times"))
    }

    fn html(&self, url: &Url) -> Result<String, CoreError> {
        let key = url.to_string();
        if let Some(value) = self.html.borrow().get(&key) {
            return Ok(value.clone());
        }
        if let Some(value) = self
            .html
            .borrow()
            .get(&url.to_string().trim_end_matches('/').to_string())
        {
            return Ok(value.clone());
        }
        let response = self.get(url)?;
        if !response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .contains("html")
        {
            return Err(web(
                "mod website did not return HTML; it may require browser interaction; check it manually",
            ));
        }
        let value = read(response)?;
        self.html.borrow_mut().insert(key, value.clone());
        Ok(value)
    }
}

fn parse_page(url: &Url, html: &str) -> Result<Release, CoreError> {
    let host = url.host_str().unwrap_or("");
    let title = capture(html, r#"(?is)<h1(?:\s[^>]*)?>(.*?)</h1>"#)
        .or_else(|| {
            capture(
                html,
                r#"(?is)<meta[^>]+property="og:title"[^>]+content="([^"]+)""#,
            )
        })
        .unwrap_or_default();
    let version = if host.contains("gta6-mods.fr") {
        capture(
            html,
            r#"(?is)class="[^"]*\bversion1\b[^"]*"[^>]*>\s*<[^>]+>([^<]+)</"#,
        )
        .or_else(|| {
            capture(
                html,
                r#"(?is)Version\s*</[^>]+>\s*</div>\s*<div[^>]*>\s*<[^>]+>([^<]+)</"#,
            )
        })
    } else if host.contains("gta6modding.net") {
        capture(html, r#"(?is)<dt>\s*Version\s*</dt>\s*<dd>([^<]+)</dd>"#)
            .or_else(|| capture(html, r#""softwareVersion"\s*:\s*"([^"]+)""#))
    } else {
        capture(
            html,
            r#"(?is)class="filenote"[^>]*>\s*(v?\d+(?:\.\d+)+(?:[-+][0-9A-Za-z.-]+)?)"#,
        )
    }

    .or_else(|| {
        if !host.contains("libertycity.net") { return None; }
        let filename = capture(html, r#"(?is)class="filename"[^>]*>([^<]+)</"#)?;
        liberty_filename_version(&filename)
    })
    .or_else(|| if host.contains("libertycity.net") { Some(String::new()) } else { None })
    .ok_or_else(|| web(format!("{} does not list a mod version; open the mod page to check manually or link a Git repository if available", url)))?;
    let mut release = Release {
        tag: version,
        name: title,
        url: url.to_string(),
        assets: Vec::new(),
        prerelease: false,
        repository: None,
        runners: super::platform::runners(&text(html)),
        linux_only: super::platform::linux_only(&text(html)),
    };
    if host.contains("gta6-mods.fr") {
        let pattern = Regex::new(r#"(?is)<a[^>]+href="([^"]*/telechargement/\d+/[^"]*)"[^>]*>"#)
            .map_err(web)?;
        if let Some(found) = pattern.captures(html) {
            let mut download = url
                .join(&decode(found.get(1).unwrap().as_str()))
                .map_err(web)?;
            download.query_pairs_mut().append_pair("download", "1");
            release
                .assets
                .push(asset(&download, "mod.zip".into(), 0, true, None));
        }
    } else if host.contains("libertycity.net") {
        let pattern = Regex::new(r#"(?is)<a[^>]+data-href="([^"]+)"[^>]*>"#).map_err(web)?;
        if let Some(found) = pattern.captures(html) {
            let download = url
                .join(&decode(found.get(1).unwrap().as_str()))
                .map_err(web)?;
            let filename = capture(html, r#"(?is)class="filename"[^>]*>([^<]+)</"#)
                .filter(|name| paths::component(name).is_ok())
                .unwrap_or_else(|| "mod.zip".into());
            release
                .assets
                .push(asset(&download, filename, 0, true, None));
        }
    }
    Ok(release)
}

pub(super) fn gta6mods_git(data: &Value) -> Option<String> {
    if let Some(url) = data
        .get("github_url")
        .and_then(Value::as_str)
        .and_then(git_url)
    {
        return Some(url);
    }
    if let Some(url) = data
        .get("source_url")
        .and_then(Value::as_str)
        .and_then(git_url)
    {
        return Some(url);
    }
    let pattern = &*GIT_PATTERN;
    for field in ["description", "install_guide"] {
        if let Some(value) = data.get(field).and_then(Value::as_str) {
            for found in pattern.find_iter(value) {
                if let Some(url) = git_url(found.as_str())
                    && !url.to_ascii_lowercase().ends_with("/vise")
                    && !url.to_ascii_lowercase().ends_with("/vicehook")
                {
                    return Some(url);
                }
            }
        }
    }
    None
}

pub(super) fn sixmods_git(data: &Value) -> Option<String> {
    data.get("latest")
        .and_then(|latest| latest.get("externalUrl"))
        .and_then(Value::as_str)
        .and_then(git_url)
}

fn sixmods_page(url: &Url, data: Value) -> Result<Release, CoreError> {
    let title = field(&data, "title").unwrap_or_default();
    let latest = data.get("latest").cloned().unwrap_or_default();
    let tag = field(&latest, "version").unwrap_or_default();
    let mut assets = Vec::new();
    if latest.get("externalUrl").and_then(Value::as_str).is_none() && !tag.is_empty() {
        let slug = data
            .get("slug")
            .and_then(Value::as_str)
            .filter(|slug| {
                !slug.is_empty()
                    && slug
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            })
            .ok_or_else(|| web("GTA6-Mods.io did not return a valid mod slug"))?;
        let mut download = url
            .join(&format!("/api/v1/mods/{slug}/download"))
            .map_err(web)?;
        download.query_pairs_mut().append_pair("v", &tag);
        let filename = format!("{slug}-{tag}.zip");
        let filename = if paths::component(&filename).is_ok() {
            filename
        } else {
            "mod.zip".into()
        };
        assets.push(asset(
            &download,
            filename,
            latest.get("sizeBytes").and_then(Value::as_u64).unwrap_or(0),
            true,
            field(&latest, "sha256"),
        ));
    }
    Ok(Release {
        tag,
        name: title,
        url: url.to_string(),
        assets,
        prerelease: false,
        repository: sixmods_git(&data),
        runners: super::platform::runners(&format!(
            "{} {}",
            field(&data, "title").unwrap_or_default(),
            field(&data, "description").unwrap_or_default()
        )),
        linux_only: super::platform::linux_only(&format!(
            "{} {}",
            field(&data, "title").unwrap_or_default(),
            field(&data, "description").unwrap_or_default()
        )),
    })
}

fn gta6mods_page(url: &Url, data: Value) -> Result<Release, CoreError> {
    let name = data
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .into();
    let tag = data
        .get("mod_version")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .into();
    let mut assets = Vec::new();
    if data
        .get("has_file")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        assets.push(asset(url, "mod.zip".into(), 0, true, None));
    }
    Ok(Release {
        tag,
        name,
        url: url.to_string(),
        assets,
        prerelease: false,
        repository: gta6mods_git(&data),
        runners: super::platform::runners(&format!(
            "{} {}",
            field(&data, "name").unwrap_or_default(),
            field(&data, "description").unwrap_or_default()
        )),
        linux_only: super::platform::linux_only(&format!(
            "{} {}",
            field(&data, "name").unwrap_or_default(),
            field(&data, "description").unwrap_or_default()
        )),
    })
}

fn resolve_git_repository(
    value: &str,
    visited: &mut Vec<String>,
    lookup: &impl Fn(&str) -> Result<(Option<String>, Vec<String>), CoreError>,
) -> Result<Option<String>, CoreError> {
    if visited.len() >= 4 {
        return Ok(None);
    }
    let mut url = Url::parse(value).map_err(web)?;
    if !website(value) {
        return Ok(None);
    }
    url.set_fragment(None);
    let key = url.as_str().trim_end_matches('/').to_owned();
    if visited.contains(&key) {
        return Ok(None);
    }
    visited.push(key);
    let (git, links) = lookup(value)?;
    if git.is_some() {
        return Ok(git);
    }
    for link in links {
        match resolve_git_repository(&link, visited, lookup) {
            Ok(Some(git)) => return Ok(Some(git)),
            Ok(None) => {}
            Err(error) => log::warn!("could not check linked mod website {link}: {error}"),
        }
    }
    Ok(None)
}

fn linked_websites(data: &Value) -> Vec<String> {
    let mut links = Vec::new();
    let mut add = |value: &str| {
        let Some(url) = Url::parse(value).ok().filter(|url| website(url.as_str())) else {
            return;
        };
        let path = url.path().trim_end_matches('/');
        if (url
            .host_str()
            .is_some_and(|host| host.contains("vise.website"))
            && (path == "/mod/vise" || path == "/mod/vicehook"))
            || !url.path_segments().is_some_and(|mut segments| {
                let first = segments.next().unwrap_or("");
                let second = segments.next().unwrap_or("");
                if url
                    .host_str()
                    .is_some_and(|host| host.contains("vise.website"))
                {
                    first == "mod" && !second.is_empty()
                } else if url
                    .host_str()
                    .is_some_and(|host| host.contains("gta6mods.site"))
                {
                    first == "mod"
                        && second.split('-').next().is_some_and(|id| {
                            !id.is_empty() && id.chars().all(|c| c.is_ascii_digit())
                        })
                } else if url
                    .host_str()
                    .is_some_and(|host| host.contains("gta6-mods.io"))
                {
                    first == "mods" && !second.is_empty()
                } else {
                    true
                }
            })
        {
            return;
        }
        if !links.contains(&url.to_string()) {
            links.push(url.to_string());
        }
    };
    if let Some(source) = data.get("source_url").and_then(Value::as_str) {
        add(source);
    }
    let pattern = &*WEB_LINK;
    for field in ["description", "install_guide"] {
        let Some(text) = data.get(field).and_then(Value::as_str) else {
            continue;
        };
        for found in pattern.find_iter(text) {
            let line = text[..found.start()]
                .rsplit('\n')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if line.contains("credit")
                || line.contains("requirement")
                || line.contains("dependency")
                || line.contains("prerequisite")
            {
                continue;
            }
            add(found
                .as_str()
                .trim_end_matches(['.', ',', ';', ':', '!', '?']));
        }
    }
    links
}

fn page_git(html: &str) -> Option<String> {
    let pattern = &*PAGE_LINK;
    let href = &*HREF;
    let title = capture(html, r#"(?is)<h1(?:\s[^>]*)?>(.*?)</h1>"#);
    let mut fallback = None;
    for link in pattern.captures_iter(html) {
        let attributes = link.get(1)?.as_str();
        let Some(url) = href
            .captures(attributes)
            .and_then(|found| found.get(1))
            .and_then(|found| git_url(&decode(found.as_str())))
        else {
            continue;
        };
        let body = text(link.get(2)?.as_str());
        let label = body.to_ascii_lowercase();
        let repository_name = Url::parse(&url)
            .ok()
            .and_then(|url| url.path_segments()?.nth(1).map(str::to_owned));
        if title
            .as_deref()
            .zip(repository_name.as_deref())
            .is_some_and(|(title, repository)| paths::distinct_mod_extension(title, repository))
        {
            continue;
        }
        if title.is_some()
            && label.contains("open the site")
            && repository_name.as_deref().is_some_and(|name| {
                paths::mod_name_key(name)
                    != paths::mod_name_key(title.as_deref().unwrap_or_default())
            })
        {
            continue;
        }
        let is_dependency = label.contains("requirement")
            || label.contains("dependency")
            || label.contains("prerequisite")
            || matches!(label.as_str(), "vise" | "vicehook" | "vice hook")
            || (label.contains("github.com/letilav0/vise") && label.contains("/releases"))
            || (label.contains("github.com/")
                && label.contains("vicehook")
                && label.contains("/releases"));
        if is_dependency
            || (url.to_ascii_lowercase().ends_with("/vise")
                || url.to_ascii_lowercase().ends_with("/vicehook"))
        {
            continue;
        }

        if label.contains("source")
            || label.contains("github")
            || label.contains("gitlab")
            || label.contains("repository")
            || attributes.contains("github")
            || attributes.contains("gitlab")
            || label.is_empty()
        {
            return Some(url);
        }
        if fallback.is_none() {
            fallback = Some(url);
        }
    }
    fallback
}

fn liberty_filename_version(filename: &str) -> Option<String> {
    let stem = std::path::Path::new(filename).file_stem()?.to_str()?;
    if let Some((_, version)) = super::paths::hyphenated_filename_version(stem) {
        return Some(version);
    }
    let pattern = &*VERSION_PATTERN;
    pattern
        .captures(stem)
        .and_then(|found| found.get(1))
        .map(|found| found.as_str().to_owned())
}

fn vise_page(url: &Url, data: Value) -> Result<Release, CoreError> {
    let data = data.get("mod").cloned().unwrap_or(data);
    let data: ViseMod = serde_json::from_value(data).map_err(web)?;
    let runners = super::platform::runners(&format!(
        "{} {}",
        data.title.as_deref().unwrap_or_default(),
        data.description.as_deref().unwrap_or_default()
    ));
    let linux_only = super::platform::linux_only(&format!(
        "{} {}",
        data.title.as_deref().unwrap_or_default(),
        data.description.as_deref().unwrap_or_default()
    ));
    let mut release = Release {
        tag: data.latest_version,
        name: data.title.unwrap_or_default(),
        url: url.to_string(),
        assets: Vec::new(),
        prerelease: false,
        repository: None,
        runners,
        linux_only,
    };
    if let (Some(path), Some(name)) = (data.download_url, data.latest_file_name) {
        let download = url.join(&path).map_err(web)?;
        release.assets.push(asset(
            &download,
            name,
            data.latest_file_size.unwrap_or(0),
            true,
            data.latest_sha256,
        ));
    }

    Ok(release)
}

fn vise_git(data: &Value) -> Option<String> {
    let data = data.get("mod").unwrap_or(data);
    if let Some(url) = data
        .get("source_url")
        .and_then(Value::as_str)
        .and_then(git_url)
    {
        return Some(url);
    }
    let description = data.get("description").and_then(Value::as_str)?;
    let pattern = &*GIT_PATTERN;
    let mut candidates: Vec<(String, i32)> = Vec::new();
    for found in pattern.find_iter(description) {
        let raw = found.as_str().trim_end_matches(['.', ',', ';', '!']);
        let Some(url) = git_url(raw) else { continue };
        if url.to_ascii_lowercase().ends_with("/vise")
            || url.to_ascii_lowercase().ends_with("/vicehook")
        {
            continue;
        }
        let line = description[..found.start()]
            .rsplit('\n')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if line.contains("credit")
            || line.contains("adapted")
            || line.contains("inspired")
            || line.contains("based on")
        {
            continue;
        }
        let score = if line.contains("source code")
            || line.contains("repository")
            || line.contains("github")
            || line.contains("gitlab")
            || line.contains("source")
        {
            3
        } else if raw.contains("/releases") || raw.contains("/issues") {
            2
        } else {
            1
        };
        if let Some((_, previous)) = candidates
            .iter_mut()
            .find(|(candidate, _)| candidate == &url)
        {
            *previous = (*previous).max(score);
        } else {
            candidates.push((url, score));
        }
    }
    candidates.sort_by_key(|item| std::cmp::Reverse(item.1));
    candidates
        .first()
        .filter(|(_, score)| *score >= 2)
        .map(|(url, _)| url.clone())
}

fn read(response: Response) -> Result<String, CoreError> {
    use std::io::Read;
    let mut value = String::new();
    response.take(MAX_PAGE + 1).read_to_string(&mut value)?;
    if value.len() as u64 > MAX_PAGE {
        return Err(web("mod website page exceeds 4 MB"));
    }
    Ok(value)
}

fn asset(
    url: &Url,
    name: String,
    size: u64,
    supported: bool,
    hash: Option<String>,
) -> ReleaseAsset {
    let mut params = HashMap::new();
    params.insert("url", url.to_string());
    if let Some(hash) = hash {
        params.insert("sha256", hash);
    }
    ReleaseAsset {
        id: 0,
        name: name.clone(),
        url: serde_json::to_string(&params).unwrap(),
        size,
        supported: supported && !super::platform::linux_asset(&name),
        reason: super::platform::linux_asset(&name)
            .then(|| "Linux-only asset; Moonpool runs on Windows".into()),
    }
}

fn capture(html: &str, pattern: &str) -> Option<String> {
    let pattern = Regex::new(pattern).ok()?;
    pattern
        .captures(html)
        .and_then(|captures| captures.get(1))
        .map(|value| text(value.as_str()))
}

fn text(value: &str) -> String {
    decode(&HTML_TAG.replace_all(value, " "))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn decode(value: &str) -> String {
    value
        .replace("&amp;", "&")
        .replace("&#038;", "&")
        .replace("&quot;", "\"")
}

fn git_url(value: &str) -> Option<String> {
    let url = Url::parse(value).ok()?;
    if !matches!(
        url.host_str(),
        Some("github.com" | "www.github.com" | "gitlab.com" | "codeberg.org" | "gitea.com")
    ) {
        return None;
    }
    let parts = url.path().trim_matches('/').split('/').collect::<Vec<_>>();
    if parts.len() < 2 || parts[0].is_empty() || parts[1].is_empty() {
        return None;
    }
    Some(format!(
        "https://{}/{}/{}",
        url.host_str()?,
        parts[0],
        parts[1].trim_end_matches(".git")
    ))
}

fn field(data: &Value, key: &str) -> Option<String> {
    data.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn web(error: impl std::fmt::Display) -> CoreError {
    CoreError::Github(error.to_string())
}

pub fn website(value: &str) -> bool {
    Url::parse(value).is_ok_and(|url| {
        matches!(
            url.host_str(),
            Some(
                "vise.website"
                    | "www.vise.website"
                    | "gta6modding.net"
                    | "www.gta6modding.net"
                    | "gta6-mods.fr"
                    | "www.gta6-mods.fr"
                    | "libertycity.net"
                    | "www.libertycity.net"
                    | "gta6mods.site"
                    | "www.gta6mods.site"
                    | "gta6-mods.io"
                    | "www.gta6-mods.io"
            )
        )
    })
}

pub fn download_target(value: &str) -> Option<(String, Option<String>)> {
    let data: HashMap<String, String> = serde_json::from_str(value).ok()?;
    Some((data.get("url")?.clone(), data.get("sha256").cloned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuses_api_and_html_within_an_operation_without_sharing_between_operations() {
        let sources = WebSources::new().unwrap();
        let api = Url::parse("https://gta6-mods.io/api/v1/mods/pad-remap").unwrap();
        let page = "https://gta6-mods.io/mods/pad-remap";
        sources.data.borrow_mut().insert(api.to_string(), serde_json::json!({
            "slug":"pad-remap","title":"Pad Remap","latest":{"version":"1.2.3","externalUrl":"https://github.com/owner/repo/releases/latest"}
        }));
        assert_eq!(
            sources.git_repository(page).unwrap().as_deref(),
            Some("https://github.com/owner/repo")
        );
        assert_eq!(sources.page(page).unwrap().tag, "1.2.3");
        assert_eq!(sources.data.borrow().len(), 1);
        assert!(WebSources::new().unwrap().data.borrow().is_empty());

        let generic = "https://gta6-mods.fr/example/";
        sources.html.borrow_mut().insert(generic.into(), r#"<h1>Example</h1><div class="version1"><div>2.3.3</div></div><a href="https://github.com/owner/repo">GitHub</a>"#.into());
        assert_eq!(
            sources.git_repository(generic).unwrap().as_deref(),
            Some("https://github.com/owner/repo")
        );
        assert_eq!(sources.page(generic).unwrap().tag, "2.3.3");
        assert_eq!(sources.html.borrow().len(), 1);
    }

    #[test]
    fn parses_versions_and_only_public_downloads_for_each_site() {
        let fr = Url::parse("https://gta6-mods.fr/example/").unwrap();
        let release = parse_page(&fr, r#"<h1>Example</h1><div class="version1"><div>2.3.3</div></div><a href="/example/telechargement/123/#actuelle">Download</a>"#).unwrap();
        assert_eq!(release.tag, "2.3.3");
        assert_eq!(
            download_target(&release.assets[0].url).unwrap().0,
            "https://gta6-mods.fr/example/telechargement/123/?download=1#actuelle"
        );
        let gated = Url::parse("https://gta6modding.net/en/mods/example").unwrap();
        let release = parse_page(&gated, r#"<h1>Example</h1><dt>Version</dt><dd>v0.5.1</dd><a data-g6m-guest-cta="1">Log in</a>"#).unwrap();
        assert_eq!(release.tag, "v0.5.1");
        assert!(release.assets.is_empty());
        let liberty = Url::parse("https://libertycity.net/files/gta-6/123-example.html").unwrap();
        let release = parse_page(&liberty, r##"<div class="filenote">1.2.2 Windows x64</div><a href="#" data-href="/index.php?do=files&amp;op=showfile&amp;v2=0&amp;lid=123">Download</a>"##).unwrap();
        assert_eq!(release.tag, "1.2.2");
        assert_eq!(
            download_target(&release.assets[0].url).unwrap().0,
            "https://libertycity.net/index.php?do=files&op=showfile&v2=0&lid=123"
        );
    }

    #[test]
    fn prefers_git_links_and_rejects_unknown_or_unsafe_sources() {
        assert_eq!(
            page_git(r#"<a href="https://github.com/owner/repo/issues">GitHub</a>"#).as_deref(),
            Some("https://github.com/owner/repo")
        );
        assert_eq!(
            page_git(r#"<a href="https://example.com/owner/repo">Other</a>"#),
            None
        );
        assert!(!website("https://vise.website.example.com/mod/test"));
        assert!(!website("https://example.com/mod/test"));
        assert!(website("https://vise.website/mod/test"));
        assert_eq!(
            git_url("https://github.com/owner/repo.git"),
            Some("https://github.com/owner/repo".into())
        );
        assert_eq!(git_url("https://github.com.evil/owner/repo"), None);
        assert!(download_target("not json").is_none());
    }

    #[test]
    fn ignores_dependency_git_links_before_the_actual_mod_repository() {
        let html = r#"<p>Requirements: <a href="https://github.com/letilav0/VISE/releases/latest">VISE</a></p><a href="https://github.com/crussong/four-wheel-motel" target="_blank"><span class="elementor-icon-list-icon"><svg></svg></span></a>"#;
        assert_eq!(
            page_git(html).as_deref(),
            Some("https://github.com/crussong/four-wheel-motel")
        );
        assert_eq!(
            page_git(r#"<a href="https://github.com/letilav0/VISE/releases/latest">VISE</a>"#),
            None
        );
        assert_eq!(
            page_git(
                r#"<a href="https://github.com/letilav0/VISE/releases/latest">https://github.com/letilav0/VISE/releases/latest</a>"#
            ),
            None
        );
        for slug in [
            "keep-it-professional-criminal-profile-rebalance",
            "stable-relationship-slower-relationship-decay",
        ] {
            let html = r#"<p>Install VISE: <a href="https://github.com/letilav0/VISE/releases/latest">https://github.com/letilav0/VISE/releases/latest</a></p><div class="version1"><div>1.0.0</div></div>"#;
            let url = Url::parse(&format!("https://gta6-mods.fr/en/{slug}/")).unwrap();
            assert_eq!(page_git(html), None);
            assert_eq!(parse_page(&url, html).unwrap().tag, "1.0.0");
        }
    }

    #[test]
    fn does_not_mistake_an_author_contact_for_a_related_extension_repo() {
        let html = r#"<h1>Fair Races</h1><a href="https://github.com/devilflippy/FairRacesAuto/releases/tag/v1.0.2">Open the site</a>"#;
        assert_eq!(page_git(html), None);
        let html = r#"<h1>Fair Races</h1><a href="https://github.com/har0x/FairRaces">Source code</a><a href="https://github.com/devilflippy/FairRacesAuto/releases/tag/v1.0.2">Open the site</a>"#;
        assert_eq!(
            page_git(html).as_deref(),
            Some("https://github.com/har0x/FairRaces")
        );
    }

    #[test]
    fn missing_libertycity_version_is_actionable_and_filename_fallback_is_explicit() {
        let url = Url::parse("https://libertycity.net/files/gta-6/250733-fair-races.html").unwrap();
        let html = r#"<h1>Fair Races</h1><div class="filenote"></div><span class="filename">fair-races_1797788365_502038.zip</span>"#;
        let release = parse_page(&url, html).unwrap();
        assert!(release.tag.is_empty());
        assert_eq!(release.name, "Fair Races");
        assert_eq!(release.assets.len(), 0);
        let html = r##"<div class="filenote"></div><span class="filename">fair-races_1797788365_502038.zip</span><a data-href="/index.php?do=files&amp;op=showfile&amp;v2=0&amp;lid=123">Download</a>"##;
        let release = parse_page(&url, html).unwrap();
        assert_eq!(release.assets[0].name, "fair-races_1797788365_502038.zip");
        let html = r#"<div class="filenote"></div><span class="filename">example-v1.2.3_1797788365.zip</span>"#;
        assert_eq!(parse_page(&url, html).unwrap().tag, "1.2.3");
        assert_eq!(
            liberty_filename_version("example_1.2.3.zip"),
            Some("1.2.3".into())
        );
        assert_eq!(
            liberty_filename_version("example-0-1-2_1797788365.zip"),
            Some("0.1.2".into())
        );
        assert_eq!(
            liberty_filename_version("fair-races_1797788365_502038.zip"),
            None
        );
    }

    #[test]
    fn parses_vise_api_and_preserves_checksum() {
        let url = Url::parse("https://vise.website/mod/example").unwrap();
        let data = serde_json::json!({"mod":{"latest_version":"1.2.3","title":"Example","download_url":"/api/v1/mods/example/download","latest_file_name":"example.zip","latest_file_size":123,"latest_sha256":"abc"}});
        let release = vise_page(&url, data).unwrap();
        assert_eq!(release.tag, "1.2.3");
        assert_eq!(release.assets[0].name, "example.zip");
        assert_eq!(
            download_target(&release.assets[0].url),
            Some((
                "https://vise.website/api/v1/mods/example/download".into(),
                Some("abc".into())
            ))
        );
    }

    #[test]
    fn finds_vise_public_source_in_description_without_mistaking_credits() {
        let data = serde_json::json!({"mod":{"source_url":null,"description":"Public source code: [GitHub](https://github.com/owner/mod)\nCredits: [Library](https://github.com/other/library)"}});
        assert_eq!(
            vise_git(&data).as_deref(),
            Some("https://github.com/owner/mod")
        );
        let data = serde_json::json!({"mod":{"source_url":null,"description":"Credits: [Library](https://github.com/other/library)"}});
        assert_eq!(vise_git(&data), None);
        let data = serde_json::json!({"mod":{"source_url":"https://github.com/explicit/repo","description":"Public source code: https://github.com/other/repo"}});
        assert_eq!(
            vise_git(&data).as_deref(),
            Some("https://github.com/explicit/repo")
        );
    }

    #[test]
    fn parses_gta6mods_metadata_and_public_git_links() {
        let url = Url::parse("https://gta6mods.site/mod/13-autodriveunlocked").unwrap();
        let data = serde_json::json!({"name":"AutoDriveUnlocked","mod_version":"2.0.0","github_url":"https://github.com/EraSoftware/AutoDriveUnlocked","has_file":true});
        let release = gta6mods_page(&url, data).unwrap();
        assert_eq!(release.tag, "2.0.0");
        assert_eq!(
            release.repository.as_deref(),
            Some("https://github.com/EraSoftware/AutoDriveUnlocked")
        );
        assert_eq!(release.assets.len(), 1);
        assert!(website(url.as_str()));
    }

    #[test]
    fn sixmods_uses_hosted_downloads_and_links_public_git_releases() {
        let url = Url::parse("https://gta6-mods.io/mods/pad-remap").unwrap();
        assert!(website(url.as_str()));
        assert!(website("https://www.gta6-mods.io/mods/pad-remap"));
        assert!(!website("https://gta6-mods.io.example.com/mods/pad-remap"));
        let data = serde_json::json!({"slug":"pad-remap","title":"Pad Remap","latest":{"version":"0.1.0","sizeBytes":199866,"sha256":"abc"}});
        let release = sixmods_page(&url, data).unwrap();
        assert_eq!(release.tag, "0.1.0");
        assert_eq!(release.assets[0].name, "pad-remap-0.1.0.zip");
        assert_eq!(
            download_target(&release.assets[0].url).unwrap(),
            (
                "https://gta6-mods.io/api/v1/mods/pad-remap/download?v=0.1.0".into(),
                Some("abc".into())
            )
        );
        let data = serde_json::json!({"slug":"wardrobe-studio","title":"Wardrobe Studio","latest":{"version":"2.4.2","externalUrl":"https://github.com/SirReborn/wardrobe-studio/releases/latest"}});
        let release = sixmods_page(&url, data).unwrap();
        assert!(release.assets.is_empty());
        assert_eq!(
            release.repository.as_deref(),
            Some("https://github.com/SirReborn/wardrobe-studio")
        );
        let data = serde_json::json!({"slug":"pad-remap","title":"Pad Remap","latest":{"version":"0.1.0","externalUrl":"https://example.com/hosted.zip"}});
        let release = sixmods_page(&url, data).unwrap();
        assert!(release.assets.is_empty());
        assert!(release.repository.is_none());
    }

    #[test]
    fn sixmods_recognizes_mod_page_links_without_accepting_unrelated_pages() {
        let linked = "https://www.gta6-mods.io/mods/pad-remap";
        let data = serde_json::json!({"description":format!("Download: {linked} and https://gta6-mods.io/about; https://gta6-mods.io.example.com/mods/pad-remap")});
        assert_eq!(linked_websites(&data), [linked]);
    }

    #[test]
    fn resolves_vise_source_through_gta6mods_to_the_mod_repository() {
        let vise = "https://vise.website/mod/diamond-casino";
        let gta6mods = "https://gta6mods.site/mod/12-diamond-casino";
        let git = "https://github.com/itzdaimy/DiamondCasino";
        let vise_data = serde_json::json!({"source_url":gta6mods,"description":"Get it at: https://gta6mods.site/mod/12-diamond-casino"});
        let gta6mods_data = serde_json::json!({"github_url":git,"description":"Credits: [VISE](https://github.com/letilav0/VISE)"});
        assert_eq!(vise_git(&vise_data), None);
        assert_eq!(linked_websites(&vise_data), [gta6mods]);
        assert_eq!(gta6mods_git(&gta6mods_data).as_deref(), Some(git));
        let mut visited = Vec::new();
        let found = resolve_git_repository(vise, &mut visited, &|url| {
            if url == vise {
                Ok((vise_git(&vise_data), linked_websites(&vise_data)))
            } else if url == gta6mods {
                Ok((
                    gta6mods_git(&gta6mods_data),
                    linked_websites(&gta6mods_data),
                ))
            } else {
                panic!("unexpected website {url}");
            }
        })
        .unwrap();
        assert_eq!(found.as_deref(), Some(git));
        assert_eq!(visited, [vise, gta6mods]);
    }

    #[test]
    fn linked_websites_avoid_cycles_credits_and_unrelated_sources() {
        let first = "https://vise.website/mod/first";
        let second = "https://gta6mods.site/mod/12-second";
        let fallback = "https://gta6mods.site/mod/13-fallback";
        let data = serde_json::json!({
            "source_url": second,
            "description": "Credits: https://gta6mods.site/mod/99-credit\nRequirements: https://vise.website/mod/vise\nGet it at: https://gta6mods.site/mod/13-fallback.\nAlso: https://example.com/mod/15-unrelated"
        });
        assert_eq!(linked_websites(&data), [second, fallback]);
        let mut visited = Vec::new();
        let found = resolve_git_repository(first, &mut visited, &|url| {
            if url == first {
                Ok((None, linked_websites(&data)))
            } else if url == second {
                Ok((None, vec![first.into()]))
            } else if url == fallback {
                Ok((Some("https://github.com/owner/fallback".into()), Vec::new()))
            } else {
                panic!("unexpected website {url}");
            }
        })
        .unwrap();
        assert_eq!(found.as_deref(), Some("https://github.com/owner/fallback"));
        assert_eq!(visited, [first, second, fallback]);
    }

    #[test]
    fn redirects_between_supported_sites_keep_the_final_host() {
        assert!(website("https://gta6-mods.fr/en/example/"));
        assert!(website("https://gta6mods.site/mod/13-autodriveunlocked"));
        assert!(!website("https://example.com/mod/13"));
    }
}
