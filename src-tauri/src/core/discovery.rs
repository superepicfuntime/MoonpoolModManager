use reqwest::blocking::Client;
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use super::error::CoreError;
use super::github::AGENT;

static README_HTML_IMAGE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r#"(?is)<img\b[^>]*\bsrc\s*=\s*["']([^"']+)["']"#).unwrap());
static README_MARKDOWN_IMAGE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?i)!\[[^\]]*]\(([^)\s]+)").unwrap());
static README_LINK: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"\[([^\]]+)]\([^)]+\)").unwrap());
static FR_LINKS: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r#"(?is)<a\b[^>]*href=["']([^"']+)["'][^>]*>(.*?)</a>"#).unwrap()
});
static FR_IMAGES: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r#"(?is)<img\b[^>]*>"#).unwrap());
static FR_SOURCE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r#"(?i)\bdata-src\s*=\s*["']([^"']+)["']"#).unwrap());
static FR_FALLBACK: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r#"(?i)\bsrc\s*=\s*["']([^"']+)["']"#).unwrap());
static FR_TITLE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?is)<h[1-6]\b[^>]*>(.*?)</h[1-6]>").unwrap());
static FR_META: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r#"(?is)<meta\b[^>]*property\s*=\s*["']og:image["'][^>]*content\s*=\s*["']([^"']+)["'][^>]*>"#).unwrap()
});
static FR_OPEN: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r#"(?is)<div\b[^>]*\bclass\s*=\s*["'][^"']*\bcdt-translated-content-description\b[^"']*["'][^>]*>"#).unwrap()
});
static FR_TAGS: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?is)</?div\b[^>]*>").unwrap());
static FR_PARAGRAPHS: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?is)<p\b[^>]*>(.*?)</p>").unwrap());
static HTML_TAG: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?is)<[^>]+>").unwrap());

#[derive(Default)]
pub(crate) struct DiscoveryCache {
    available: std::collections::HashMap<String, (bool, Instant)>,
    details: std::collections::HashMap<String, (RepositoryDetails, Instant)>,
}

impl DiscoveryCache {
    fn cached_available(&self, repo: &str) -> Option<bool> {
        self.available
            .get(repo)
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(60))
            .map(|(value, _)| *value)
    }
    fn store_available(&mut self, repo: &str, value: Option<bool>) {
        if let Some(value) = value {
            self.available.insert(repo.into(), (value, Instant::now()));
        }
    }
    fn cached_details(&self, repo: &str) -> Option<RepositoryDetails> {
        self.details
            .get(repo)
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(120))
            .map(|(value, _)| value.clone())
    }
    fn store_details(&mut self, repo: &str, value: RepositoryDetails) {
        if value.0.is_some()
            || value.1.is_some()
            || !value.2.is_empty()
            || value.3
            || !value.4.is_empty()
        {
            self.details.insert(repo.into(), (value, Instant::now()));
        }
    }
}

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
    #[serde(default)]
    pub runners: Vec<String>,
    #[serde(default)]
    pub linux_only: bool,
    #[serde(default)]
    pub dependencies: Vec<super::dependencies::Dependency>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryResult {
    pub mods: Vec<DiscoveryMod>,
    pub errors: Vec<String>,
    pub has_more: bool,
}

pub(crate) fn discover(
    query: &str,
    page: usize,
    source: &str,
    cache: &std::sync::Mutex<DiscoveryCache>,
) -> Result<DiscoveryResult, CoreError> {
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
    let sources = std::thread::scope(|scope| {
        let mut jobs = Vec::new();
        if source.is_empty() || source == "VISE" {
            jobs.push(("VISE", scope.spawn(|| vise(&client, query, page))));
        }
        if source.is_empty() || source == "GTA6Mods" {
            jobs.push(("GTA6Mods", scope.spawn(|| gta6mods(&client, query, page))));
        }
        if (source.is_empty() || source == "GTA6 Mods FR") && page == 1 {
            jobs.push((
                "GTA6 Mods FR",
                scope.spawn(|| gta6mods_fr(&client, query).map(|mods| (mods, false))),
            ));
        }
        if source.is_empty() || source == "GTA6-Mods.io" {
            jobs.push((
                "GTA6-Mods.io",
                scope.spawn(|| sixmods(&client, query, page)),
            ));
        }
        if source.is_empty() || source == "Git repositories" {
            jobs.push((
                "Git repositories",
                scope.spawn(|| {
                    Ok(curated_page(repositories(query), page, |repo| {
                        let cached = cache
                            .lock()
                            .ok()
                            .and_then(|cache| cache.cached_available(repo));
                        if let Some(value) = cached {
                            return value;
                        }
                        let value = repository_available_status(&client, repo);
                        if let Ok(mut cache) = cache.lock() {
                            cache.store_available(repo, value);
                        }
                        value.unwrap_or(true)
                    }))
                }),
            ));
        }
        jobs.into_iter()
            .map(|(name, job)| (name, job.join()))
            .collect::<Vec<_>>()
    });
    for (name, outcome) in sources {
        match outcome {
            Ok(Ok((mods, more))) => {
                result.mods.extend(mods);
                result.has_more |= more;
            }
            Ok(Err(error)) if name != "GTA6 Mods FR" || source == name => {
                result.errors.push(format!("{name}: {error}"))
            }
            Ok(Err(_)) => {}
            Err(_) => result
                .errors
                .push(format!("{name}: discovery request failed")),
        }
    }
    merge(&mut result.mods);
    result.mods.retain(|item| {
        !item.linux_only && !super::platform::linux_only(&format!("{} {}", item.name, item.summary))
    });
    if result.mods.is_empty() {
        result.has_more = false;
    }
    enrich_repositories(&client, &mut result.mods, cache);
    Ok(result)
}

fn curated_page(
    mods: Vec<DiscoveryMod>,
    page: usize,
    available: impl Fn(&str) -> bool + Send + Sync,
) -> (Vec<DiscoveryMod>, bool) {
    let available = &available;
    let mut selected = Vec::new();
    let offset = (page - 1) * 12;
    let mut more = false;
    for chunk in (0..mods.len()).step_by(8) {
        let end = (chunk + 8).min(mods.len());
        let checked = std::thread::scope(|scope| {
            let jobs = mods[chunk..end]
                .iter()
                .map(|item| {
                    let repo = item.repository.as_deref().unwrap_or_default();
                    scope.spawn(move || available(repo))
                })
                .collect::<Vec<_>>();
            jobs.into_iter()
                .map(|job| job.join().unwrap_or(true))
                .collect::<Vec<_>>()
        });
        for (item, available) in mods[chunk..end].iter().zip(checked) {
            if !available {
                continue;
            }
            if selected.len() == offset + 12 {
                more = true;
                break;
            }
            selected.push(item.clone());
        }
        if more {
            break;
        }
    }
    (selected.into_iter().skip(offset).collect(), more)
}

fn repository_available_status(client: &Client, repo: &str) -> Option<bool> {
    if repo.is_empty() {
        return Some(false);
    }
    let response = client
        .head(format!("https://github.com/{repo}"))
        .timeout(std::time::Duration::from_secs(5))
        .send();
    match response {
        Ok(response) => repository_status(repo, response.status()),
        Err(error) => {
            log::warn!("could not check curated repository {repo}: {error}");
            None
        }
    }
}

fn repository_status(repo: &str, status: reqwest::StatusCode) -> Option<bool> {
    match status {
        reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::GONE => Some(false),
        status if status.is_success() || status.is_redirection() => Some(true),
        status => {
            log::warn!("could not check curated repository {repo}: {status}");
            None
        }
    }
}

fn enrich_repositories(
    client: &Client,
    mods: &mut Vec<DiscoveryMod>,
    cache: &std::sync::Mutex<DiscoveryCache>,
) {
    let mut candidates = mods
        .iter_mut()
        .filter(|item| {
            item.sources
                .iter()
                .any(|source| source == "Git repositories")
                && item.repository.is_some()
        })
        .collect::<Vec<_>>();
    for chunk in candidates.chunks_mut(8) {
        std::thread::scope(|scope| {
            let mut jobs = Vec::new();
            for item in chunk {
                let repo = item.repository.clone().unwrap();
                let client = client.clone();
                let cached = cache
                    .lock()
                    .ok()
                    .and_then(|cache| cache.cached_details(&repo));
                if let Some(details) = cached {
                    jobs.push((item, Some(details), None));
                } else {
                    jobs.push((
                        item,
                        None,
                        Some(scope.spawn(move || repository_details(&client, &repo))),
                    ));
                }
            }
            for (item, details, job) in jobs {
                let details = details.or_else(|| {
                    let value = job?.join().ok()?.ok()?;
                    if let Ok(mut cache) = cache.lock() {
                        cache.store_details(item.repository.as_deref()?, value.clone());
                    }
                    Some(value)
                });
                if let Some((summary, thumbnail, runners, linux_only, dependencies)) = details {
                    item.dependencies = dependencies;
                    item.runners = super::platform::merge_runners(&item.runners, &runners);
                    if item.sources.len() == 1 {
                        item.linux_only |= linux_only;
                    }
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
    mods.retain(|item| !item.linux_only);
}

type RepositoryDetails = (
    Option<String>,
    Option<String>,
    Vec<String>,
    bool,
    Vec<super::dependencies::Dependency>,
);

fn repository_details(client: &Client, repo: &str) -> Result<RepositoryDetails, CoreError> {
    let url = format!("https://raw.githubusercontent.com/{repo}/HEAD/README.md");
    let response = client
        .get(&url)
        .timeout(std::time::Duration::from_secs(5))
        .send()
        .map_err(error)?;
    if !response.status().is_success() {
        if response.status() != reqwest::StatusCode::NOT_FOUND
            && response.status() != reqwest::StatusCode::GONE
        {
            return Err(error(format!(
                "curated README returned {}",
                response.status()
            )));
        }
        return Ok((None, None, Vec::new(), false, Vec::new()));
    }
    let mut content = String::new();
    use std::io::Read;
    response
        .take(256 * 1024)
        .read_to_string(&mut content)
        .map_err(error)?;
    let (summary, thumbnail) = readme_details(&content, repo);
    Ok((
        summary,
        thumbnail,
        super::platform::runners(&content),
        super::platform::linux_only(&content),
        super::dependencies::requirements(&content),
    ))
}

fn readme_details(content: &str, repo: &str) -> (Option<String>, Option<String>) {
    let mut thumbnail = None;
    let (html_image, markdown_image) = (&*README_HTML_IMAGE, &*README_MARKDOWN_IMAGE);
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
    let links = &*README_LINK;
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
            "superepicfuntime/UniversalSettings",
            "Universal Settings",
            "Native pause-menu settings for installed VISE mods",
        ),
        (
            "superepicfuntime/PandaMart",
            "Panda Mart",
            "Adds VISE phone apps for gameplay and money-based purchases",
        ),
        (
            "superepicfuntime/NoWitnesses",
            "No Witnesses",
            "Prevents unseen quiet kills from giving a wanted level; Windows VISE fork",
        ),
        (
            "superepicfuntime/LivelyNPCs",
            "Lively NPCs",
            "Adapts street life to time, weather and wanted level; Windows VISE fork",
        ),
        (
            "superepicfuntime/BetterPartner",
            "Better Partner",
            "Adds a partner to GTA VI through VISE",
        ),
        (
            "superepicfuntime/SteamControllerPlus",
            "Steam Controller Plus",
            "Steam Controller support for GTA VI using Tequila Native; in development",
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
        (
            "SIEMIPIER/Bank-Heist-Mod",
            "Bank Heist",
            "Adds playable bank heists and vault missions to GTA VI",
        ),
        (
            "pbweb-studio/superhuman-mod",
            "Superhuman",
            "Adds flight, telekinesis, laser eyes, and super speed",
        ),
        (
            "JCdaLord/tennis-anyone",
            "Tennis, Anyone?",
            "Adds playable tennis matches and a tournament to GTA VI",
        ),
        (
            "MenfaMAN/auxvi",
            "AuxVI",
            "Adds Spotify playlists, albums, and podcasts to the in-game radio menu",
        ),
        (
            "Vausito/mirror-styles",
            "Mirror Styles",
            "Adds purchased hairstyles, beards, and makeup to the safehouse mirror",
        ),
        (
            "NoseeMods/nosee-ink",
            "Nosee Ink",
            "Adds tattoo studios and tattoos for Jason and Lucia",
        ),
        (
            "bwcon/vice-hud-meters",
            "Vice HUD Meters",
            "Shows and controls relationship and criminal profile meters",
        ),
        (
            "pictoe/vice-living",
            "Vice Living",
            "Adds housing, furniture, garages, businesses, and character customization",
        ),
        (
            "ACDevkit/Kerosene",
            "Kerosene",
            "Mod menu and trainer with optional gameplay plugins",
        ),
        (
            "dazacode/phone-kit",
            "phone-kit",
            "Runs phone apps including Wallet and GRUDGE",
        ),
        (
            "0x000NULL/vicehook",
            "ViceHook",
            "Script hook and trainer with ViceMenu, ViceJS and ViceModSdk",
        ),
        (
            "DracoZs/ViceX",
            "ViceX",
            "Trainer and mod menu with gameplay options",
        ),
        (
            "banane-dev/GTA6-AutoStash-Trunk-Loot",
            "AutoStash",
            "Consolidates trunk loot into fewer stash bags",
        ),
        (
            "huarata/BiggerWallet",
            "Bigger Wallet",
            "Raises the cash carrying limit",
        ),
        (
            "lehenanfsteven-byte/cops-control-overhaul",
            "Cops Control Overhaul",
            "Adds police traffic stops, checks and searches; includes a wheel plugin",
        ),
        (
            "kGierek/dynamic-weather-seasons",
            "Dynamic Weather & Seasons",
            "Adds changing weather and seasons to free roam",
        ),
        (
            "peva3/enrage-vi",
            "enRAGE VI",
            "Adds rival crews, grudges and gang hideouts; includes the GRUDGE phone app",
        ),
        (
            "khalil-soul/FocusLoot",
            "FocusLoot",
            "Highlights loot through walls while using Focus",
        ),
        (
            "utachiwana/gta6-honest-races",
            "Honest Races",
            "Removes rubber banding from races",
        ),
        (
            "AvixWinner/open-all-interiors",
            "Open All Interiors",
            "Opens locked interiors and adds indoor weapons and teleports",
        ),
        (
            "goox-oss/JusticeMod",
            "Police Justice",
            "Makes NPC criminals receive wanted stars and be hunted by police",
        ),
        (
            "LeProta/Street-Services",
            "Street Services",
            "Adds night-time street encounters",
        ),
        (
            "FnafguyBE/realistic-guns-by-back2back",
            "Realistic Guns by Back2Back",
            "Weapon names, barrel smoke and distance-sensitive gun sounds",
        ),
        (
            "Solilord/special-weapons-buyable",
            "Special Weapons Buyable",
            "Adds special weapons to gun shops",
        ),
        (
            "devilflippy/Under-Cover-Carry",
            "Under Cover Carry",
            "Conceals a long gun under suitable outerwear",
        ),
        (
            "Yannam-Builds/better-speedometer",
            "Better Speedometer",
            "Adds a speedometer with gear, RPM, fuel and flight information",
        ),
        (
            "sephirods/coil-fsd",
            "Coil FSD",
            "Adds autonomous driving with a radar plugin for land, sea and air vehicles",
        ),
        (
            "netscaper-74/DriveView",
            "DriveView",
            "Turns the first-person view into corners and adds camera options",
        ),
        (
            "LoronsoDev/gta6-vise-mods",
            "ImmersiveLights",
            "Keeps brake lights active while the vehicle is stopped",
        ),
        (
            "KronosQC21/Kronos-True-Traffic",
            "Kronos True Traffic",
            "Adds traffic reactions to sirens, lane changes and flashing lights",
        ),
        (
            "maltyjava/VI-Reinforced-Vehicle-Parts",
            "VI Reinforced Vehicle Parts",
            "Adds reinforced parts, bulletproof windows and tires to the mod shop",
        ),
        (
            "Alexr03/x3Inferno",
            "x3Inferno",
            "Adds fire and smoke trails to crashed planes",
        ),
        (
            "sjackp/brians-boatworks-marina",
            "Brian's Boatworks & Marina",
            "Adds boat registration, repairs, customization, storage and sales",
        ),
        (
            "sjackp/otaria-mattias-yacht",
            "Otaria (Mattia's Yacht)",
            "Restores Mattia's yacht as a home",
        ),
        (
            "sjackp/rauls-houseboat",
            "Raul's Houseboat",
            "Restores Raul's houseboat as a home",
        ),
        (
            "sjackp/y-hotel-safehouse",
            "The Y Hotel Safehouse",
            "Keeps the Y Hotel suite after Chapter 4",
        ),
        (
            "CrumbleCode/vi-interiors-win",
            "VI Interiors",
            "Makes more buildings enterable",
        ),
        (
            "sjackp/glove-compartment",
            "Glove Compartment",
            "Unlocks hidden, story and NPC gloves in the wardrobe",
        ),
        (
            "MasterRoshiHehe/Immersive-Clothing",
            "Immersive Clothing",
            "Reduces clipping and lets selected clothes move naturally",
        ),
        (
            "Vausito/persistent-makeup",
            "Persistent Makeup",
            "Keeps Lucia's makeup from wearing off",
        ),
        (
            "Sweet-Victory/protagonist-swap-mod",
            "Protagonist Swap",
            "Lets you play as a side character",
        ),
        (
            "Clairikus/Purchasable-And-Wearable-Gloves-Mod",
            "Purchasable and Wearable Gloves",
            "Adds gloves to clothing stores and makes them wearable",
        ),
        (
            "davehornik/afk-screen",
            "AFK Screen",
            "Shows a neon idle screen with character stats",
        ),
        (
            "clemthohere/district-logos-always",
            "District Logos Always",
            "Displays the district logo whenever you enter a district",
        ),
        (
            "lethaltoast/MinimapBlips",
            "Minimap Blips",
            "Restores people and police blips on the minimap",
        ),
        (
            "NeuralAgent001/RIP-Advisor",
            "RIP Advisor",
            "Adds a parody social network for rating places on your phone",
        ),
        (
            "Peron4TheWin/SideMissionMarkers",
            "Side Mission Markers",
            "Adds map markers and description cards for side missions",
        ),
        (
            "speedlemur/dlss5-neural-sliders",
            "DLSS 5 Neural Sliders",
            "Adds ReShade controls for DLSS 5",
        ),
        (
            "ghostinthecamera/GITC-Uplift",
            "GITC Uplift",
            "Enables DLSS 5 neural rendering through ReShade for virtual photography",
        ),
        (
            "nocturnalworship5-glitch/gta6-golden-hour-director",
            "Golden Hour & Neon Vice Lighting Director",
            "Adds cinematic lighting looks, wet streets and a photo studio",
        ),
        ("sov87/hdr-larp", "HDR LARP", "Fixes HDR output"),
        (
            "dashdogy/MFG-Unlocker",
            "MFG Unlocker",
            "Unlocks DLSS Multi Frame Generation on supported RTX cards",
        ),
        (
            "0xAuro/NativeFirstPerson",
            "Native First Person",
            "Toggles the native first-person camera and adjusts FOV",
        ),
        (
            "FeelFried/No-star-glare-GTA6",
            "No Star Glare",
            "Removes star-shaped glare around bright lights",
        ),
        (
            "ZBGC/Real-Brands-VI",
            "Real Brands VI",
            "Replaces fictional vehicle and firearm brands with real brands",
        ),
        (
            "robin00795/gta6-real-car-logos",
            "Real Car Logos",
            "Replaces fictional vehicle badges and names with real ones",
        ),
        (
            "robin00795/gta6-welcome-to-miami",
            "Welcome to Miami",
            "Replaces signs and place names to turn Vice City into Miami",
        ),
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
            runners: super::platform::runners(&format!("{name} {summary}")),
            linux_only: super::platform::linux_only(&format!("{name} {summary}")),
            dependencies: Vec::new(),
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
            existing.runners = super::platform::merge_runners(&existing.runners, &item.runners);
            existing.linux_only |= item.linux_only;
            for (source, url) in item.sources.iter().zip(item.urls.iter()) {
                if !existing.sources.contains(source) {
                    existing.sources.push(source.clone());
                    existing.urls.push(url.clone());
                }
            }
            if existing.repository.is_none() {
                existing.repository = item.repository;
            }
            for dependency in item.dependencies {
                if !existing
                    .dependencies
                    .iter()
                    .any(|old| old.id.eq_ignore_ascii_case(&dependency.id))
                {
                    existing.dependencies.push(dependency);
                }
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
    let (links, images, source, fallback, title) = (
        &*FR_LINKS,
        &*FR_IMAGES,
        &*FR_SOURCE,
        &*FR_FALLBACK,
        &*FR_TITLE,
    );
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
            runners: Vec::new(),
            linux_only: false,
            dependencies: Vec::new(),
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
                        item.runners = super::platform::merge_runners(
                            &item.runners,
                            &super::platform::runners(&summary),
                        );
                        item.linux_only |= super::platform::linux_only(&summary);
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
    let meta = &*FR_META;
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
    let open = &*FR_OPEN;
    let Some(open) = open.find(html) else {
        return String::new();
    };
    let rest = &html[open.end()..];
    let tags = &*FR_TAGS;
    let mut depth = 1;
    for tag in tags.find_iter(rest) {
        if tag.as_str().starts_with("</") {
            depth -= 1;
        } else if !tag.as_str().ends_with("/>") {
            depth += 1;
        }
        if depth == 0 {
            let paragraphs = &*FR_PARAGRAPHS;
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
    let value = HTML_TAG.replace_all(value, " ");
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
                    runners: super::platform::runners(&format!(
                        "{} {}",
                        name,
                        field(item, "summary").unwrap_or_default()
                    )),
                    linux_only: super::platform::linux_only(&format!(
                        "{} {}",
                        name,
                        field(item, "summary").unwrap_or_default()
                    )),
                    dependencies: Vec::new(),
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
                    repository: super::web_sources::gta6mods_git(item),
                    sources: Vec::new(),
                    urls: Vec::new(),
                    installed_id: None,
                    installed_version: None,
                    installed_status: None,
                    runners: super::platform::runners(&format!(
                        "{} {}",
                        name,
                        field(item, "description").unwrap_or_default()
                    )),
                    linux_only: super::platform::linux_only(&format!(
                        "{} {}",
                        name,
                        field(item, "description").unwrap_or_default()
                    )),
                    dependencies: Vec::new(),
                })
            })
            .collect(),
        more,
    ))
}

fn sixmods(
    client: &Client,
    query: &str,
    page: usize,
) -> Result<(Vec<DiscoveryMod>, bool), CoreError> {
    let page = page.to_string();
    let mut params = vec![("page", page.as_str())];
    if !query.is_empty() {
        params.push(("q", query));
    }
    let data: Value = client
        .get("https://gta6-mods.io/api/v1/mods")
        .query(&params)
        .send()
        .map_err(error)?
        .error_for_status()
        .map_err(error)?
        .json()
        .map_err(error)?;
    sixmods_items(data)
}

fn sixmods_items(data: Value) -> Result<(Vec<DiscoveryMod>, bool), CoreError> {
    let items = data
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| error("the source did not return a mod list"))?;
    let page = data.get("page").and_then(Value::as_u64).unwrap_or(1);
    let more = data
        .get("pageCount")
        .and_then(Value::as_u64)
        .is_some_and(|count| page < count);
    Ok((
        items
            .iter()
            .filter_map(|item| {
                let slug = item.get("slug")?.as_str()?;
                if slug.is_empty()
                    || !slug
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                {
                    return None;
                }
                let title = item.get("title")?.as_str()?;
                let latest = item.get("latest");
                Some(DiscoveryMod {
                    id: format!("sixmods:{slug}"),
                    name: title.into(),
                    summary: field(item, "summary").unwrap_or_default(),
                    source: "GTA6-Mods.io".into(),
                    url: format!("https://gta6-mods.io/mods/{slug}"),
                    version: latest.and_then(|value| field(value, "version")),
                    category: field(item, "category"),
                    added: field(item, "createdAt"),
                    updated: field(item, "updatedAt"),
                    downloads: item
                        .get("stats")
                        .and_then(|stats| stats.get("downloads"))
                        .and_then(Value::as_u64),
                    thumbnail: field(item, "coverUrl")
                        .filter(|value| value.starts_with("https://media.gta6-mods.io/")),
                    repository: super::web_sources::sixmods_git(item),
                    sources: Vec::new(),
                    urls: Vec::new(),
                    installed_id: None,
                    installed_version: None,
                    installed_status: None,
                    runners: super::platform::runners(&format!(
                        "{} {}",
                        title,
                        field(item, "summary").unwrap_or_default()
                    )),
                    linux_only: super::platform::linux_only(&format!(
                        "{} {}",
                        title,
                        field(item, "summary").unwrap_or_default()
                    )),
                    dependencies: Vec::new(),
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
    fn caches_confirmed_availability_and_meaningful_details_only() {
        let mut cache = DiscoveryCache::default();
        cache.store_available(
            "owner/repo",
            repository_status("owner/repo", reqwest::StatusCode::NOT_FOUND),
        );
        cache.store_available(
            "owner/transient",
            repository_status("owner/transient", reqwest::StatusCode::TOO_MANY_REQUESTS),
        );
        assert_eq!(cache.cached_available("owner/repo"), Some(false));
        assert_eq!(cache.cached_available("owner/transient"), None);
        cache.available.insert(
            "owner/repo".into(),
            (false, Instant::now() - Duration::from_secs(61)),
        );
        assert_eq!(cache.cached_available("owner/repo"), None);

        cache.store_details("owner/empty", (None, None, Vec::new(), false, Vec::new()));
        assert!(cache.cached_details("owner/empty").is_none());
        cache.store_details(
            "owner/repo",
            (Some("summary".into()), None, Vec::new(), false, Vec::new()),
        );
        assert_eq!(
            cache.cached_details("owner/repo").unwrap().0.as_deref(),
            Some("summary")
        );
        cache.details.insert(
            "owner/repo".into(),
            (
                (None, None, Vec::new(), true, Vec::new()),
                Instant::now() - Duration::from_secs(121),
            ),
        );
        assert!(cache.cached_details("owner/repo").is_none());
    }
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
            runners: Vec::new(),
            linux_only: false,
            dependencies: Vec::new(),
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
            runners: Vec::new(),
            linux_only: false,
            dependencies: Vec::new(),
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

    #[test]
    fn merged_discovery_preserves_runner_evidence() {
        let mut first = repositories("diamond");
        first[0].runners = vec!["Tequila".into()];
        let mut second = first[0].clone();
        second.id = "website:diamond".into();
        second.source = "VISE".into();
        second.runners = vec!["LMB".into()];
        first.push(second);
        merge(&mut first);
        assert_eq!(first[0].runners, ["Tequila", "LMB"]);
    }

    #[test]
    fn curated_repositories_include_verified_gameplay_mods_and_search_terms() {
        for (query, repository) in [
            ("bank heist", "SIEMIPIER/Bank-Heist-Mod"),
            ("superhuman", "pbweb-studio/superhuman-mod"),
            ("tennis", "JCdaLord/tennis-anyone"),
            ("spotify", "MenfaMAN/auxvi"),
            ("hairstyles", "Vausito/mirror-styles"),
            ("tattoos", "NoseeMods/nosee-ink"),
            ("relationship", "bwcon/vice-hud-meters"),
            ("housing", "pictoe/vice-living"),
            ("kerosene", "ACDevkit/Kerosene"),
            ("wallet", "dazacode/phone-kit"),
            ("honest races", "utachiwana/gta6-honest-races"),
            ("grudge", "peva3/enrage-vi"),
            ("police justice", "goox-oss/JusticeMod"),
            ("radar", "sephirods/coil-fsd"),
            ("boatworks", "sjackp/brians-boatworks-marina"),
            ("makeup", "Vausito/persistent-makeup"),
            ("minimap blips", "lethaltoast/MinimapBlips"),
            ("hdr", "sov87/hdr-larp"),
        ] {
            let results = repositories(query);
            assert!(
                results
                    .iter()
                    .any(|item| item.repository.as_deref() == Some(repository)),
                "{query}"
            );
            assert!(results.iter().all(|item| item.source == "Git repositories"
                && item.url.starts_with("https://github.com/")));
        }
        let all = repositories("");
        assert_eq!(
            all.len(),
            all.iter()
                .map(|item| item.id.to_ascii_lowercase())
                .collect::<std::collections::HashSet<_>>()
                .len()
        );
    }

    #[test]
    fn curated_repositories_include_owned_windows_mods_and_exclude_pengvin_originals() {
        for (query, repository) in [
            ("universal settings", "superepicfuntime/UniversalSettings"),
            ("panda mart", "superepicfuntime/PandaMart"),
            ("no witnesses", "superepicfuntime/NoWitnesses"),
            ("lively npcs", "superepicfuntime/LivelyNPCs"),
            ("better partner", "superepicfuntime/BetterPartner"),
            ("steam controller", "superepicfuntime/SteamControllerPlus"),
        ] {
            assert!(
                repositories(query)
                    .iter()
                    .any(|item| item.repository.as_deref() == Some(repository)),
                "{query}"
            );
        }
        for repository in [
            "SilentProvider244/no-witnesses",
            "mirrox1337/lively-npcs",
            "SilentProvider244/radio-memory",
            "Leering/PandaMart",
            "superepicfuntime/ViseTweaks",
            "superepicfuntime/ViDiag",
        ] {
            assert!(
                !repositories("")
                    .iter()
                    .any(|item| item.repository.as_deref() == Some(repository)),
                "{repository}"
            );
        }
    }

    #[test]
    fn curated_repository_status_hides_only_confirmed_broken_links() {
        for status in [reqwest::StatusCode::NOT_FOUND, reqwest::StatusCode::GONE] {
            assert_eq!(repository_status("owner/repo", status), Some(false));
        }
        for status in [
            reqwest::StatusCode::OK,
            reqwest::StatusCode::MOVED_PERMANENTLY,
        ] {
            assert_eq!(repository_status("owner/repo", status), Some(true));
        }
        for status in [
            reqwest::StatusCode::FORBIDDEN,
            reqwest::StatusCode::TOO_MANY_REQUESTS,
            reqwest::StatusCode::SERVICE_UNAVAILABLE,
        ] {
            assert_eq!(repository_status("owner/repo", status), None);
        }
    }

    #[test]
    fn curated_pagination_hides_broken_links_before_selecting_results() {
        let mods = repositories("");
        let broken = mods[0].repository.clone().unwrap();
        let (page, more) = curated_page(mods.clone(), 1, |repo| repo != broken);
        assert_eq!(page.len(), 12);
        assert!(more);
        assert_eq!(page[0].repository, mods[1].repository);
        assert!(
            !page
                .iter()
                .any(|item| item.repository.as_deref() == Some(broken.as_str()))
        );
        let (page, _) = curated_page(mods.clone(), 2, |repo| repo != broken);
        assert_eq!(page[0].repository, mods[13].repository);
        let (page, more) = curated_page(mods, 1, |_| false);
        assert!(page.is_empty());
        assert!(!more);
    }

    #[test]
    fn curated_pagination_stops_checking_after_finding_the_next_available_item() {
        let mods = repositories("");
        let checked = std::sync::atomic::AtomicUsize::new(0);
        let (page, more) = curated_page(mods.clone(), 1, |_| {
            checked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            true
        });
        assert_eq!(page.len(), 12);
        assert!(more);
        assert_eq!(checked.load(std::sync::atomic::Ordering::Relaxed), 16);
        let (page, more) = curated_page(mods, 1, |_| false);
        assert!(page.is_empty());
        assert!(!more);
    }

    #[test]
    fn sixmods_api_preserves_listing_order_and_metadata() {
        let data = json!({"page":2,"pageCount":3,"items":[{"slug":"zeta","title":"Zeta","summary":"First","category":"characters","latest":{"version":"1.0","externalUrl":"https://github.com/owner/zeta/releases/latest"},"stats":{"downloads":10},"coverUrl":"https://media.gta6-mods.io/cover.webp"},{"slug":"alpha","title":"Alpha","summary":"Second","latest":{"version":"2.0"},"stats":{"downloads":2}}]});
        let (items, more) = sixmods_items(data).unwrap();
        assert!(more);
        assert_eq!(
            items
                .iter()
                .map(|item| item.name.as_str())
                .collect::<Vec<_>>(),
            ["Zeta", "Alpha"]
        );
        assert_eq!(items[0].source, "GTA6-Mods.io");
        assert_eq!(items[0].url, "https://gta6-mods.io/mods/zeta");
        assert_eq!(
            items[0].repository.as_deref(),
            Some("https://github.com/owner/zeta")
        );
        assert_eq!(items[0].downloads, Some(10));
        assert_eq!(
            items[0].thumbnail.as_deref(),
            Some("https://media.gta6-mods.io/cover.webp")
        );
    }
}
