use reqwest::blocking::Client;
use serde::Serialize;
use serde_json::{Value, json};

use super::error::CoreError;
use super::github::AGENT;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryMod {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub source: String,
    pub url: String,
    pub version: Option<String>,
    pub category: Option<String>,
    pub added: Option<String>,
    pub updated: Option<String>,
    pub downloads: Option<u64>,
    pub thumbnail: Option<String>,
    pub repository: Option<String>,
    pub sources: Vec<String>,
    pub urls: Vec<String>,
    pub installed_id: Option<String>,
    pub installed_version: Option<String>,
    pub installed_status: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryResult {
    pub mods: Vec<DiscoveryMod>,
    pub errors: Vec<String>,
    pub has_more: bool,
}

pub fn discover(query: &str, page: usize, source: &str) -> Result<DiscoveryResult, CoreError> {
    let query = query.trim();
    if query.len() > 100 {
        return Err(error("search must be 100 characters or fewer"));
    }
    if page == 0 || page > 100 {
        return Err(error("invalid discovery page"));
    }
    let client = Client::builder()
        .user_agent(AGENT)
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(error)?;
    let mut result = DiscoveryResult {
        mods: Vec::new(),
        errors: Vec::new(),
        has_more: false,
    };
    if source.is_empty() || source == "VISE" {
        match vise(&client, query, page) {
            Ok((mods, more)) => {
                result.mods.extend(mods);
                result.has_more |= more;
            }
            Err(error) => result.errors.push(format!("VISE: {error}")),
        }
    }
    if source.is_empty() || source == "GTA6Mods" {
        match gta6mods(&client, query, page) {
            Ok((mods, more)) => {
                result.mods.extend(mods);
                result.has_more |= more;
            }
            Err(error) => result.errors.push(format!("GTA6Mods: {error}")),
        }
    }
    if (source.is_empty() || source == "GTA6 Mods FR")
        && page == 1
        && let Ok(mods) = gta6mods_fr(&client, query)
    {
        result.mods.extend(mods);
    }
    let curated = if source.is_empty() || source == "Git repositories" {
        repositories(query)
    } else {
        Vec::new()
    };
    let offset = (page - 1) * 12;
    result.has_more |= curated.len() > offset + 12;
    result
        .mods
        .extend(curated.into_iter().skip(offset).take(12));
    merge(&mut result.mods);
    if result.mods.is_empty() {
        result.has_more = false;
    }
    enrich_repositories(&client, &mut result.mods);
    if page > 1 {
        result
            .mods
            .sort_by(|left, right| left.name.cmp(&right.name));
    }
    Ok(result)
}

fn enrich_repositories(client: &Client, mods: &mut [DiscoveryMod]) {
    let mut candidates = mods
        .iter_mut()
        .filter(|item| {
            item.sources
                .iter()
                .any(|source| source == "Git repositories")
                && item.repository.is_some()
        })
        .collect::<Vec<_>>();
    for chunk in candidates.chunks_mut(4) {
        std::thread::scope(|scope| {
            let mut jobs = Vec::new();
            for item in chunk {
                let repo = item.repository.clone().unwrap();
                let client = client.clone();
                jobs.push((
                    item,
                    scope.spawn(move || repository_details(&client, &repo)),
                ));
            }
            for (item, job) in jobs {
                if let Ok(Ok((summary, thumbnail))) = job.join() {
                    if (item.source == "Git repositories" || item.summary.len() < 80)
                        && let Some(summary) = summary
                    {
                        item.summary = summary;
                    }
                    if item
                        .thumbnail
                        .as_deref()
                        .is_none_or(|value| value.contains("opengraph.githubassets.com"))
                        && let Some(thumbnail) = thumbnail
                    {
                        item.thumbnail = Some(thumbnail);
                    }
                }
            }
        });
    }
}

fn repository_details(
    client: &Client,
    repo: &str,
) -> Result<(Option<String>, Option<String>), CoreError> {
    let url = format!("https://raw.githubusercontent.com/{repo}/HEAD/README.md");
    let response = client
        .get(&url)
        .timeout(std::time::Duration::from_secs(5))
        .send()
        .map_err(error)?;
    if !response.status().is_success() {
        return Ok((None, None));
    }
    let mut content = String::new();
    use std::io::Read;
    response
        .take(256 * 1024)
        .read_to_string(&mut content)
        .map_err(error)?;
    Ok(readme_details(&content, repo))
}

fn readme_details(content: &str, repo: &str) -> (Option<String>, Option<String>) {
    let mut thumbnail = None;
    let html_image = regex::Regex::new(r#"(?is)<img\b[^>]*\bsrc\s*=\s*["']([^"']+)["']"#).unwrap();
    let markdown_image = regex::Regex::new(r"(?i)!\[[^\]]*]\(([^)\s]+)").unwrap();
    for raw in html_image
        .captures_iter(content)
        .chain(markdown_image.captures_iter(content))
        .filter_map(|capture| capture.get(1))
        .map(|value| value.as_str())
    {
        if raw.contains("badge") || raw.contains("shields.io") || raw.contains("actions/workflows")
        {
            continue;
        }
        if let Some(url) = readme_image(raw, repo) {
            thumbnail = Some(url);
            break;
        }
    }
    let mut summary = Vec::new();
    let links = regex::Regex::new(r"\[([^\]]+)]\([^)]+\)").unwrap();
    for block in content.split("\n\n") {
        let lines = block
            .lines()
            .filter(|line| {
                !line.trim().is_empty()
                    && !line
                        .trim_start()
                        .starts_with(['#', '!', '<', '[', '|', '-', '*', '>'])
            })
            .collect::<Vec<_>>();
        let text = lines.join(" ");
        let text = links
            .replace_all(&text, "$1")
            .replace('`', "")
            .trim()
            .to_owned();
        if text.len() < 35
            || text.contains("http")
            || text.contains("badge")
            || text.to_ascii_lowercase().starts_with("install")
        {
            continue;
        }
        summary.push(text);
        if summary.iter().map(String::len).sum::<usize>() >= 170 || summary.len() >= 2 {
            break;
        }
    }
    (
        if summary.is_empty() {
            None
        } else {
            Some(summary.join(" ").chars().take(450).collect())
        },
        thumbnail,
    )
}

fn readme_image(raw: &str, repo: &str) -> Option<String> {
    let base = url::Url::parse(&format!("https://raw.githubusercontent.com/{repo}/HEAD/")).ok()?;
    let mut url = base.join(raw).ok()?;
    if url.host_str() == Some("github.com") && url.path().contains("/blob/") {
        let path = url.path().replace("/blob/", "/");
        url = url::Url::parse(&format!("https://raw.githubusercontent.com{path}")).ok()?;
    }
    if !matches!(
        url.host_str(),
        Some("raw.githubusercontent.com" | "user-images.githubusercontent.com")
    ) {
        return None;
    }
    let path = url.path().to_ascii_lowercase();
    if ![".png", ".jpg", ".jpeg", ".webp", ".gif"]
        .iter()
        .any(|extension| path.ends_with(extension))
        && url.host_str() != Some("user-images.githubusercontent.com")
    {
        return None;
    }
    Some(url.to_string())
}

fn repositories(query: &str) -> Vec<DiscoveryMod> {
    let query = query.to_ascii_lowercase();
    [
        (
            "letilav0/VISE",
            "VISE",
            "Native GTA VI mod loader for Lua scripts and plugins",
        ),
        (
            "dtrack2/better-exhaust-flames",
            "Better Exhaust Flames",
            "Adds customizable exhaust flames to vehicles",
        ),
        (
            "nilszh/clear-water",
            "Clear Water",
            "Adjusts water clarity and appearance",
        ),
        (
            "Zlizz3R/faster-startup",
            "Faster Startup",
            "Reduces startup time for GTA VI",
        ),
        (
            "itdoesntmatterwhoiam/fluid-smoke-dynamics",
            "Fluid Smoke Dynamics",
            "Adds dynamic smoke effects to vehicles",
        ),
        (
            "kunaiss/GTA-6-Custom-Radio-Station",
            "GTA6 Custom Radio",
            "Adds custom radio stations to GTA VI",
        ),
        (
            "garuspl/gta6-gps-hud",
            "GPS Arrows",
            "Adds GPS navigation arrows to the HUD",
        ),
        (
            "pdkomito/hud-manager-gta6",
            "HUD Manager",
            "Controls HUD elements and visibility",
        ),
        (
            "Peron4TheWin/IncreasedStashBagSize",
            "Increased Stash Bag Size",
            "Increases the capacity of the vehicle stash bag",
        ),
        (
            "utachiwana/gta6-nearby-secrets",
            "Nearby Secrets",
            "Helps locate nearby secrets in GTA VI",
        ),
        ("Leering/PandaMart", "Panda Mart", "Panda Mart gameplay mod"),
        (
            "jnsdias/smart-trunk",
            "Smart Trunk",
            "Adds smarter vehicle trunk behavior",
        ),
        (
            "nemojinn/subtitles-plus",
            "Subtitles Plus",
            "Expands subtitle coverage and behavior",
        ),
        (
            "ItsOutlawzs/That-RV-Life",
            "That RV Life",
            "Adds RV-focused gameplay",
        ),
        (
            "Nereziel/vi-ammo-capacity",
            "VI Ammo Capacity",
            "Adjusts ammo capacity",
        ),
        ("vicegarage/vicegarage", "Vice Garage", "Vehicle garage"),
        (
            "bagelshootingvertigo/vise-apps",
            "VISE Apps",
            "Applications for the VISE mod loader",
        ),
        ("Alexr03/x3GPS", "x3GPS", "GPS navigation for GTA VI"),
        (
            "itzdaimy/DiamondCasino",
            "Diamond Casino",
            "Adds casino games to the in-game phone",
        ),
        (
            "EraSoftware/AutoDriveUnlocked",
            "AutoDriveUnlocked",
            "Unlocks and improves vehicle autodrive",
        ),
        (
            "kisskk7645-cmyk/GTA6-Ultimate-Realistic-Gun-Sounds",
            "Ultimate Realistic Gun Sounds",
            "Adds realistic weapon sound effects",
        ),
        (
            "Modmee/modmee-character-editor",
            "Modmee Character Editor",
            "Character editor",
        ),
        ("keiranross/nofilter", "No Filter", "Screen filters"),
        (
            "michaelpopi1/GTA-VI-Rich-Presence",
            "GTA VI Rich Presence",
            "Discord rich presence",
        ),
        (
            "aeternitas97/epilogue-vi",
            "Epilogue VI",
            "Story continuation",
        ),
        ("keiranross/HelpMe", "Help Me", "Emergency services"),
        ("noburuboer/gta6-no-honor", "No Honor", "Criminal profile"),
        ("ttolerantss/ViceEditor", "Vice Editor", "Video editor"),
    ]
    .into_iter()
    .filter(|(repo, name, summary)| {
        query.is_empty()
            || format!("{repo} {name} {summary}")
                .to_ascii_lowercase()
                .contains(&query)
    })
    .map(|(repo, name, summary)| {
        let url = format!("https://github.com/{repo}");
        DiscoveryMod {
            id: format!("git:{repo}"),
            name: name.into(),
            summary: summary.into(),
            source: "Git repositories".into(),
            url: url.clone(),
            version: None,
            category: None,
            added: None,
            updated: None,
            downloads: None,
            thumbnail: Some(format!("https://opengraph.githubassets.com/1/{repo}")),
            repository: Some(repo.into()),
            sources: vec!["Git repositories".into()],
            urls: vec![url],
            installed_id: None,
            installed_version: None,
            installed_status: None,
        }
    })
    .collect()
}

fn merge(mods: &mut Vec<DiscoveryMod>) {
    let mut merged: Vec<DiscoveryMod> = Vec::new();
    for mut item in std::mem::take(mods) {
        if item.sources.is_empty() {
            item.sources.push(item.source.clone());
        }
        if item.urls.is_empty() {
            item.urls.push(item.url.clone());
        }
        let existing = merged.iter_mut().find(|existing| {
            (item.repository.as_ref().is_some_and(|repo| {
                existing
                    .repository
                    .as_ref()
                    .is_some_and(|other| repo.eq_ignore_ascii_case(other))
            }) && !super::paths::distinct_mod_extension(&item.name, &existing.name))
                || normalized_name(&item.name) == normalized_name(&existing.name)
        });
        if let Some(existing) = existing {
            for (source, url) in item.sources.iter().zip(item.urls.iter()) {
                if !existing.sources.contains(source) {
                    existing.sources.push(source.clone());
                    existing.urls.push(url.clone());
                }
            }
            if existing.repository.is_none() {
                existing.repository = item.repository;
            }
            if existing.source == "Git repositories" && !item.summary.is_empty() {
                existing.summary = item.summary;
            }
            if existing.thumbnail.is_none() || existing.source == "Git repositories" {
                existing.thumbnail = item.thumbnail;
            }
            if existing.version.is_none() {
                existing.version = item.version;
            }
            if existing.category.is_none() {
                existing.category = item.category;
            }
            if existing.downloads.is_none() {
                existing.downloads = item.downloads;
            }
        } else {
            merged.push(item);
        }
    }
    *mods = merged;
}

fn normalized_name(name: &str) -> String {
    super::paths::mod_name_key(name)
}

pub fn installed(result: &mut DiscoveryResult, mods: &[super::import::CatalogMod]) {
    for item in &mut result.mods {
        let matching = mods.iter().find(|mod_item| {
            !super::paths::distinct_mod_extension(&item.name, &mod_item.name)
                && (item.repository.as_ref().is_some_and(|repo| {
                    mod_item
                        .repository
                        .as_ref()
                        .is_some_and(|other| normalize_repo(repo) == normalize_repo(other))
                }) || item
                    .urls
                    .iter()
                    .chain(std::iter::once(&item.url))
                    .any(|url| {
                        mod_item
                            .source_url
                            .as_ref()
                            .is_some_and(|source| source.eq_ignore_ascii_case(url))
                    })
                    || normalized_name(&item.name) == normalized_name(&mod_item.name))
        });
        if let Some(matching) = matching {
            item.installed_id = Some(matching.id.clone());
            item.installed_version = Some(matching.version.clone());
            item.installed_status = Some(matching.status.clone());
        }
    }
}

fn normalize_repo(value: &str) -> String {
    let value = value
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .to_ascii_lowercase();
    value
        .strip_prefix("https://github.com/")
        .unwrap_or(&value)
        .to_owned()
}

fn gta6mods_fr(client: &Client, query: &str) -> Result<Vec<DiscoveryMod>, CoreError> {
    let url = if query.is_empty() {
        "https://gta6-mods.fr/en/".into()
    } else {
        format!(
            "https://gta6-mods.fr/en/?s={}",
            url::form_urlencoded::byte_serialize(query.as_bytes()).collect::<String>()
        )
    };
    let html = client
        .get(url)
        .header("Accept", "text/html,application/xhtml+xml")
        .header("Accept-Language", "en-US,en;q=0.9")
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .send()
        .map_err(error)?
        .error_for_status()
        .map_err(error)?
        .text()
        .map_err(error)?;
    let links = regex::Regex::new(r#"(?is)<a\b[^>]*href=["']([^"']+)["'][^>]*>(.*?)</a>"#)
        .map_err(error)?;
    let images = regex::Regex::new(r#"(?is)<img\b[^>]*>"#).map_err(error)?;
    let source = regex::Regex::new(r#"(?i)\bdata-src\s*=\s*["']([^"']+)["']"#).map_err(error)?;
    let fallback = regex::Regex::new(r#"(?i)\bsrc\s*=\s*["']([^"']+)["']"#).map_err(error)?;
    let title = regex::Regex::new(r"(?is)<h[1-6]\b[^>]*>(.*?)</h[1-6]>").map_err(error)?;
    let cards = html.contains("mod-title") || html.contains("titre-mods");
    let mut found = Vec::new();
    let mut thumbnails = std::collections::HashMap::new();
    for link in links.captures_iter(&html) {
        let raw = link.get(1).unwrap().as_str();
        let Ok(url) = url::Url::parse(raw)
            .or_else(|_| url::Url::parse("https://gta6-mods.fr").unwrap().join(raw))
        else {
            continue;
        };
        let parts = url.path().trim_matches('/').split('/').collect::<Vec<_>>();
        if url.host_str() != Some("gta6-mods.fr")
            || parts.len() != 2
            || parts[0] != "en"
            || fr_non_mod_slug(parts[1])
            || parts[1].is_empty()
        {
            continue;
        }
        let body = link.get(2).unwrap().as_str();
        let card = body.contains("mod-title") || body.contains("titre-mods");
        let name = title
            .captures(body)
            .and_then(|capture| capture.get(1))
            .map(|capture| text(capture.as_str()))
            .unwrap_or_else(|| text(body));
        if is_navigation_label(&name) {
            continue;
        }
        let thumbnail = images
            .find(body)
            .and_then(|image| {
                source
                    .captures(image.as_str())
                    .or_else(|| fallback.captures(image.as_str()))
            })
            .and_then(|capture| capture.get(1))
            .map(|value| value.as_str())
            .filter(|value| value.starts_with("https://img.gta6-mods.fr/"))
            .map(str::to_owned);
        if cards && !card && thumbnail.is_none() {
            continue;
        }
        if let Some(thumbnail) = &thumbnail {
            thumbnails
                .entry(url.to_string())
                .or_insert_with(|| thumbnail.clone());
        }
        if name.len() < 3 || name.len() > 120 {
            if let Some(thumbnail) = thumbnail
                && let Some(item) = found
                    .iter_mut()
                    .find(|item: &&mut DiscoveryMod| item.url == url.as_str())
            {
                item.thumbnail = Some(thumbnail);
            }
            continue;
        }
        if let Some(existing) = found.iter_mut().find(|item| item.url == url.as_str()) {
            if existing.thumbnail.is_none() {
                existing.thumbnail = thumbnail.or_else(|| thumbnails.get(url.as_str()).cloned());
            }
            continue;
        }
        if cards && !card {
            continue;
        }
        found.push(DiscoveryMod {
            id: format!("fr:{}", parts[1]),
            name,
            summary: String::new(),
            source: "GTA6 Mods FR".into(),
            url: url.to_string(),
            version: None,
            category: None,
            added: None,
            updated: None,
            downloads: None,
            thumbnail: thumbnail.or_else(|| thumbnails.get(url.as_str()).cloned()),
            repository: None,
            sources: Vec::new(),
            urls: Vec::new(),
            installed_id: None,
            installed_version: None,
            installed_status: None,
        });
    }
    if found.is_empty() && html.contains("Just a moment") {
        return Err(error("this site requires browser interaction"));
    }
    found.truncate(12);
    for chunk in found.chunks_mut(3) {
        std::thread::scope(|scope| {
            let mut jobs = Vec::new();
            for item in chunk {
                let url = item.url.clone();
                jobs.push((item, scope.spawn(move || fr_details(client, &url))));
            }
            for (item, job) in jobs {
                if let Ok(Ok((summary, thumbnail))) = job.join() {
                    if !summary.is_empty() {
                        item.summary = summary;
                    }
                    if item.thumbnail.is_none() {
                        item.thumbnail = thumbnail;
                    }
                }
            }
        });
    }
    Ok(found)
}

fn fr_details(client: &Client, url: &str) -> Result<(String, Option<String>), CoreError> {
    let request = || {
        client.get(url).header("Accept", "text/html,application/xhtml+xml").header("Accept-Language", "en-US,en;q=0.9").header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
    };
    let mut response = request().send().map_err(error)?;
    if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        log::warn!("GTA6 Mods FR discovery detail rate limited; retrying once");
        std::thread::sleep(std::time::Duration::from_secs(1));
        response = request().send().map_err(error)?;
    }
    let html = response
        .error_for_status()
        .map_err(error)?
        .text()
        .map_err(error)?;
    let meta = regex::Regex::new(r#"(?is)<meta\b[^>]*property\s*=\s*["']og:image["'][^>]*content\s*=\s*["']([^"']+)["'][^>]*>"#).map_err(error)?;
    let thumbnail = meta
        .captures(&html)
        .and_then(|capture| capture.get(1))
        .map(|value| value.as_str())
        .filter(|value| value.starts_with("https://img.gta6-mods.fr/"))
        .map(str::to_owned);
    let summary = fr_description(&html);
    Ok((summary.chars().take(320).collect(), thumbnail))
}

fn fr_description(html: &str) -> String {
    let Ok(open) = regex::Regex::new(
        r#"(?is)<div\b[^>]*\bclass\s*=\s*["'][^"']*\bcdt-translated-content-description\b[^"']*["'][^>]*>"#,
    ) else {
        return String::new();
    };
    let Some(open) = open.find(html) else {
        return String::new();
    };
    let rest = &html[open.end()..];
    let Ok(tags) = regex::Regex::new(r"(?is)</?div\b[^>]*>") else {
        return String::new();
    };
    let mut depth = 1;
    for tag in tags.find_iter(rest) {
        if tag.as_str().starts_with("</") {
            depth -= 1;
        } else if !tag.as_str().ends_with("/>") {
            depth += 1;
        }
        if depth == 0 {
            let Ok(paragraphs) = regex::Regex::new(r"(?is)<p\b[^>]*>(.*?)</p>") else {
                return String::new();
            };
            return paragraphs
                .captures_iter(&rest[..tag.start()])
                .map(|capture| text(capture.get(1).unwrap().as_str()))
                .find(|value| !value.trim().is_empty())
                .unwrap_or_else(|| text(&rest[..tag.start()]));
        }
    }
    String::new()
}

fn text(value: &str) -> String {
    let value = regex::Regex::new(r"(?is)<[^>]+>")
        .unwrap()
        .replace_all(value, " ");
    value
        .replace("&amp;", "&")
        .replace("&rsquo;", "’")
        .replace("&lsquo;", "‘")
        .replace("&ldquo;", "“")
        .replace("&rdquo;", "”")
        .replace("&nbsp;", " ")
        .replace("&#8217;", "’")
        .replace("&#039;", "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_navigation_label(name: &str) -> bool {
    let name = name
        .trim()
        .trim_end_matches(['.', '!'])
        .to_ascii_lowercase();
    ["view all ", "see all ", "show all "].iter().any(|prefix| {
        name.starts_with(prefix)
            && ["most ", "top ", "latest ", "new ", "popular ", "featured "]
                .iter()
                .any(|word| {
                    name.strip_prefix(prefix)
                        .is_some_and(|rest| rest.starts_with(word))
                })
    }) || matches!(
        name.as_str(),
        "view all"
            | "view all mods"
            | "see all"
            | "see all mods"
            | "show all"
            | "show all mods"
            | "read more"
            | "learn more"
            | "community rules"
            | "terms of use"
            | "legal notice"
            | "legal notices"
            | "contact"
            | "cookie policy"
            | "privacy policy"
            | "intellectual property & reporting"
            | "intellectual property and reporting"
            | "i forgot my password"
            | "contact us"
            | "terms and conditions"
            | "manage my cookies"
            | "registration"
            | "log in"
            | "sign in"
    )
}

fn fr_non_mod_slug(slug: &str) -> bool {
    let slug = slug.to_ascii_lowercase();
    [
        "categories",
        "registration",
        "put-a-mod-online",
        "wp-json",
        "wp-admin",
        "mods",
        "profile",
        "contact",
        "faq",
        "about",
        "search",
        "login",
        "log-in",
        "sign-in",
        "sitemap",
        "feed",
        "blog",
        "news",
        "guides",
        "articles",
        "forum",
        "discord",
        "support",
    ]
    .contains(&slug.as_str())
        || [
            "community-rules",
            "terms",
            "legal",
            "cookie",
            "privacy",
            "intellectual-property",
            "reinitialisation",
            "reset-password",
            "forgot",
            "password-reset",
            "manage-cookies",
        ]
        .iter()
        .any(|part| slug.contains(part))
        || slug.starts_with("contact-")
        || slug.starts_with("login-")
        || slug.starts_with("sign-in-")
}

fn vise(client: &Client, query: &str, page: usize) -> Result<(Vec<DiscoveryMod>, bool), CoreError> {
    let page_text = page.to_string();
    let mut params = vec![("limit", "12"), ("page", &page_text)];
    if !query.is_empty() {
        params.push(("q", query));
    }
    let data: Value = client
        .get("https://vise.website/api/v1/mods")
        .query(&params)
        .send()
        .map_err(error)?
        .error_for_status()
        .map_err(error)?
        .json()
        .map_err(error)?;
    let items = data
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| error("the source did not return a mod list"))?;
    let more = data
        .get("pages")
        .and_then(Value::as_u64)
        .is_some_and(|pages| (page as u64) < pages);
    Ok((
        items
            .iter()
            .filter_map(|item| {
                let slug = item.get("slug")?.as_str()?;
                let name = item.get("title")?.as_str()?;
                Some(DiscoveryMod {
                    id: format!("vise:{slug}"),
                    name: name.into(),
                    summary: field(item, "summary").unwrap_or_default(),
                    source: "VISE".into(),
                    url: format!("https://vise.website/mod/{slug}"),
                    version: field(item, "latest_version"),
                    category: field(item, "category"),
                    added: field(item, "created_at"),
                    updated: field(item, "updated_at"),
                    downloads: item.get("downloads").and_then(Value::as_u64),
                    thumbnail: field(item, "cover_url")
                        .and_then(|path| {
                            url::Url::parse("https://vise.website")
                                .ok()?
                                .join(&path)
                                .ok()
                        })
                        .map(|url| url.to_string()),
                    repository: field(item, "source_url").filter(|value| {
                        value.contains("github.com")
                            || value.contains("gitlab.com")
                            || value.contains("git.gtahub.st")
                    }),
                    sources: Vec::new(),
                    urls: Vec::new(),
                    installed_id: None,
                    installed_version: None,
                    installed_status: None,
                })
            })
            .collect(),
        more,
    ))
}

fn gta6mods(
    client: &Client,
    query: &str,
    page: usize,
) -> Result<(Vec<DiscoveryMod>, bool), CoreError> {
    let mut body = json!({"sort":"newest","limit":12,"page":page});
    if !query.is_empty() {
        body["search"] = json!(query);
    }
    let data: Value = client
        .post("https://gta6mods.site/api/mods/list")
        .json(&body)
        .send()
        .map_err(error)?
        .error_for_status()
        .map_err(error)?
        .json()
        .map_err(error)?;
    let items = data
        .get("mods")
        .and_then(Value::as_array)
        .ok_or_else(|| error("the source did not return a mod list"))?;
    let more = data
        .get("totalPages")
        .and_then(Value::as_u64)
        .is_some_and(|pages| (page as u64) < pages);
    Ok((
        items
            .iter()
            .filter_map(|item| {
                let id = item.get("id")?.as_u64()?;
                let name = item.get("name")?.as_str()?;
                let slug = slug(name);
                Some(DiscoveryMod {
                    id: format!("gta6mods:{id}"),
                    name: name.into(),
                    summary: field(item, "description").unwrap_or_default(),
                    source: "GTA6Mods".into(),
                    url: format!(
                        "https://gta6mods.site/mod/{id}{}{}",
                        if slug.is_empty() { "" } else { "-" },
                        slug
                    ),
                    version: field(item, "mod_version"),
                    category: field(item, "category"),
                    added: field(item, "uploaded_at"),
                    updated: field(item, "updated_at").or_else(|| field(item, "uploaded_at")),
                    downloads: item.get("downloads").and_then(Value::as_u64),
                    thumbnail: field(item, "thumbnail")
                        .and_then(|path| {
                            url::Url::parse("https://cdn.gta6mods.site")
                                .ok()?
                                .join(&path)
                                .ok()
                        })
                        .map(|url| url.to_string()),
                    repository: field(item, "github_url"),
                    sources: Vec::new(),
                    urls: Vec::new(),
                    installed_id: None,
                    installed_version: None,
                    installed_status: None,
                })
            })
            .collect(),
        more,
    ))
}

fn slug(name: &str) -> String {
    name.to_ascii_lowercase()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            }
        })
        .collect::<String>()
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

fn field(item: &Value, key: &str) -> Option<String> {
    item.get(key).and_then(Value::as_str).map(str::to_owned)
}
fn error(message: impl std::fmt::Display) -> CoreError {
    CoreError::Github(message.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fr_listing_prefers_lazy_thumbnail_over_placeholder() {
        let source = regex::Regex::new(r#"(?i)\bdata-src\s*=\s*["']([^"']+)["']"#).unwrap();
        let fallback = regex::Regex::new(r#"(?i)\bsrc\s*=\s*["']([^"']+)["']"#).unwrap();
        let image = r#"<img src="data:image/svg+xml,placeholder" data-src="https://img.gta6-mods.fr/real.webp">"#;
        let value = source
            .captures(image)
            .or_else(|| fallback.captures(image))
            .unwrap()
            .get(1)
            .unwrap()
            .as_str();
        assert_eq!(value, "https://img.gta6-mods.fr/real.webp");
    }
    #[test]
    fn combines_matching_names_and_repositories_from_multiple_sources() {
        let mut mods = repositories("diamond");
        mods.push(DiscoveryMod {
            id: "vise:diamond".into(),
            name: "Diamond Casino".into(),
            summary: "Website".into(),
            source: "VISE".into(),
            url: "https://vise.website/mod/diamond-casino".into(),
            version: Some("1".into()),
            category: None,
            added: None,
            updated: None,
            downloads: None,
            thumbnail: None,
            repository: None,
            sources: Vec::new(),
            urls: Vec::new(),
            installed_id: None,
            installed_version: None,
            installed_status: None,
        });
        merge(&mut mods);
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].sources.len(), 2);
        assert!(mods[0].repository.is_some());
    }
    #[test]
    fn fr_description_uses_the_translated_container_not_other_page_paragraphs() {
        let html = r#"<p>Wrong paragraph outside the mod description.</p><div class="cdt-translated-content cdt-translated-content-description" data-cdt-field="description"><div><p>Correct &amp; translated description.</p><p>Second paragraph.</p></div></div><p>Wrong after.</p>"#;
        assert_eq!(fr_description(html), "Correct & translated description.");
        assert_eq!(fr_description("<p>Wrong only</p>"), "");
    }
    #[test]
    fn filters_navigation_labels_from_discovery() {
        assert!(is_navigation_label("View All"));
        assert!(is_navigation_label(" VIEW ALL MODS "));
        for label in [
            "Community Rules",
            "Terms Of Use",
            "Legal Notice",
            "Contact",
            "Cookie Policy",
            "Privacy Policy",
            "Intellectual Property & Reporting",
            "I Forgot My Password.",
        ] {
            assert!(is_navigation_label(label));
        }
        for slug in [
            "community-rules",
            "terms-of-use",
            "legal-notices",
            "contact",
            "cookie-policy",
            "privacy-policy",
            "intellectual-property-and-reporting",
            "reinitialisation-du-mot-de-passe",
        ] {
            assert!(fr_non_mod_slug(slug));
        }
        assert!(!fr_non_mod_slug("fair-races"));
        assert!(!is_navigation_label("View All Mods Mod"));
        assert!(!is_navigation_label("Diamond Casino"));
    }

    #[test]
    fn related_extension_mods_are_not_merged_or_marked_installed() {
        let base = DiscoveryMod {
            id: "base".into(),
            name: "Fair Races".into(),
            summary: String::new(),
            source: "VISE".into(),
            url: "https://vise.website/mod/fair-races".into(),
            version: None,
            category: None,
            added: None,
            updated: None,
            downloads: None,
            thumbnail: None,
            repository: Some("devilflippy/FairRacesAuto".into()),
            sources: Vec::new(),
            urls: Vec::new(),
            installed_id: None,
            installed_version: None,
            installed_status: None,
        };
        let extension = DiscoveryMod {
            id: "extension".into(),
            name: "FairRacesAuto".into(),
            url: "https://vise.website/mod/fairracesauto".into(),
            ..base.clone()
        };
        let mut mods = vec![base, extension];
        merge(&mut mods);
        assert_eq!(mods.len(), 2);
        let installed_mod = super::super::import::CatalogMod {
            id: "fairracesauto".into(),
            name: "FairRacesAuto".into(),
            version: "1".into(),
            source: "archive".into(),
            status: "enabled".into(),
            repository: Some("devilflippy/FairRacesAuto".into()),
            source_url: None,
            added_at: String::new(),
            loader: false,
            settings_available: None,
            new_config_defaults: false,
        };
        let mut result = DiscoveryResult {
            mods,
            errors: Vec::new(),
            has_more: false,
        };
        installed(&mut result, &[installed_mod]);
        assert!(result.mods[0].installed_id.is_none());
        assert_eq!(
            result.mods[1].installed_id.as_deref(),
            Some("fairracesauto")
        );
    }
    #[test]
    fn slugifies_public_mod_names() {
        assert_eq!(slug("Virtual Garages"), "virtual-garages");
        assert_eq!(slug("Kiffeurs — Lucia Pedicure"), "kiffeurs-lucia-pedicure");
    }
    #[test]
    fn curated_readmes_use_project_images_and_meaningful_descriptions() {
        let readme = "# Mod\n![badge](https://img.shields.io/badge/test)\n\nThis mod adds realistic vehicle handling and lets you tune each car from the pause menu.\n\n![preview](assets/preview.png)\n\n## Install\nRun the installer.";
        let (summary, image) = readme_details(readme, "owner/repo");
        assert!(summary.unwrap().contains("vehicle handling"));
        assert_eq!(
            image.as_deref(),
            Some("https://raw.githubusercontent.com/owner/repo/HEAD/assets/preview.png")
        );
    }
}
