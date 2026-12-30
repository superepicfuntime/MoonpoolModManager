use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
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

pub struct WebSources {
    client: Client,
}

#[derive(Deserialize)]
struct ViseMod {
    latest_version: String,
    title: Option<String>,
    download_url: Option<String>,
    latest_file_name: Option<String>,
    latest_file_size: Option<u64>,
    latest_sha256: Option<String>,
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
        })
    }

    pub fn page(&self, value: &str) -> Result<Release, CoreError> {
        let url = Url::parse(value).map_err(web)?;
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
        ) {
            return Err(web("unsupported mod website"));
        }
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
            let response = self.get(&api)?;
            let data: Value = response.json().map_err(web)?;
            return vise_page(&url, data);
        }
        let html = self.html(&url)?;
        parse_page(&url, &html)
    }

    pub fn git_repository(&self, value: &str) -> Result<Option<String>, CoreError> {
        let url = Url::parse(value).map_err(web)?;
        let host = url.host_str().unwrap_or("");
        if !website(value) {
            return Ok(None);
        }
        if host.contains("vise.website") {
            let slug = url
                .path()
                .strip_prefix("/mod/")
                .and_then(|path| path.trim_end_matches('/').split('/').next())
                .filter(|slug| !slug.is_empty())
                .ok_or_else(|| web("invalid VISE mod URL"))?;
            let data: Value = self
                .get(&url.join(&format!("/api/v1/mods/{slug}")).map_err(web)?)?
                .json()
                .map_err(web)?;
            return Ok(data["mod"]["source_url"].as_str().and_then(git_url));
        }
        Ok(page_git(&self.html(&url)?))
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
            )
        ) {
            return Err(web("unsupported download host"));
        }
        self.download_inner(&url, filename, directory, 0)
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
        for _ in 0..4 {
            let response = self.client.get(current.clone()).send().map_err(web)?;
            if response.status().is_redirection() {
                let next = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or_else(|| web("mod website returned a redirect without a destination"))?;
                let next = current.join(next).map_err(web)?;
                if next.host_str() != url.host_str()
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
                return Err(web(format!("mod website returned {}", response.status())));
            }
            return Ok(response);
        }
        Err(web("mod website redirected too many times"))
    }

    fn html(&self, url: &Url) -> Result<String, CoreError> {
        let response = self.get(url)?;
        if !response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .contains("html")
        {
            return Err(web("mod website did not return HTML"));
        }
        read(response)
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

fn page_git(html: &str) -> Option<String> {
    let pattern = Regex::new(r#"(?is)<a\b([^>]+)>(.*?)</a>"#).ok()?;
    let href = Regex::new(r#"(?i)\bhref\s*=\s*["']([^"']+)["']"#).ok()?;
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
    let pattern =
        Regex::new(r"(?i)(?:^|[-_])v?(\d+\.\d+(?:\.\d+)?(?:[-+][0-9A-Za-z.-]+)?)(?:[-_.]|$)")
            .ok()?;
    pattern
        .captures(stem)
        .and_then(|found| found.get(1))
        .map(|found| found.as_str().to_owned())
}

fn vise_page(url: &Url, data: Value) -> Result<Release, CoreError> {
    let data = data.get("mod").cloned().unwrap_or(data);
    let data: ViseMod = serde_json::from_value(data).map_err(web)?;
    let mut release = Release {
        tag: data.latest_version,
        name: data.title.unwrap_or_default(),
        url: url.to_string(),
        assets: Vec::new(),
        prerelease: false,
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
        name,
        url: serde_json::to_string(&params).unwrap(),
        size,
        supported,
        reason: None,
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
    decode(&Regex::new(r"(?is)<[^>]+>").unwrap().replace_all(value, " "))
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
}
