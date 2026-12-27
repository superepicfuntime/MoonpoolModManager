use std::io::ErrorKind;
use std::process::{Command, Output};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::error::CoreError;

const TOKEN_LIFETIME: Duration = Duration::from_secs(60);
static TOKEN: Mutex<Option<(Instant, Option<String>)>> = Mutex::new(None);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubAuthStatus {
    pub available: bool,
    pub authenticated: bool,
    pub login: Option<String>,
    pub source: Option<String>,
}

#[derive(Deserialize)]
struct Status {
    hosts: std::collections::HashMap<String, Vec<Account>>,
}

#[derive(Deserialize)]
struct Account {
    login: Option<String>,
    active: Option<bool>,
    state: Option<String>,
    #[serde(rename = "tokenSource")]
    token_source: Option<String>,
}

fn command(args: &[&str]) -> Result<Output, CoreError> {
    let mut command = Command::new("gh");
    command.args(args);
    #[cfg(windows)]
    if args.get(1) != Some(&"login") {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command.output().map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            CoreError::Github(
                "GitHub CLI (gh) is not installed; install it to use system authentication".into(),
            )
        } else {
            CoreError::Github(format!("could not run GitHub CLI: {error}"))
        }
    })
}

fn environment_token() -> Option<String> {
    std::env::var("GITHUB_TOKEN")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            std::env::var("GH_TOKEN")
                .ok()
                .filter(|value| !value.trim().is_empty())
        })
}

pub fn token() -> Option<String> {
    if let Some(token) = environment_token() {
        return Some(token);
    }
    let mut cached = TOKEN.lock().ok()?;
    if let Some((read, token)) = cached.as_ref()
        && read.elapsed() < TOKEN_LIFETIME
    {
        return token.clone();
    }
    let token = system_token();
    *cached = Some((Instant::now(), token.clone()));
    token
}

fn forget_token() {
    if let Ok(mut cached) = TOKEN.lock() {
        *cached = None;
    }
}

fn system_token() -> Option<String> {
    let output = command(&["auth", "token", "--hostname", "github.com"]).ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

pub fn status() -> Result<GithubAuthStatus, CoreError> {
    if environment_token().is_some() {
        return Ok(GithubAuthStatus {
            available: true,
            authenticated: true,
            login: None,
            source: Some("environment".into()),
        });
    }
    let output = match command(&[
        "auth",
        "status",
        "--hostname",
        "github.com",
        "--json",
        "hosts",
    ]) {
        Ok(output) => output,
        Err(error)
            if matches!(error, CoreError::Github(_))
                && error.to_string().contains("not installed") =>
        {
            return Ok(GithubAuthStatus {
                available: false,
                authenticated: false,
                login: None,
                source: None,
            });
        }
        Err(error) => return Err(error),
    };
    if !output.status.success() && output.stdout.is_empty() {
        return Err(CoreError::Github(
            "GitHub CLI could not read authentication status".into(),
        ));
    }
    parse_status(&output.stdout)
}

fn parse_status(data: &[u8]) -> Result<GithubAuthStatus, CoreError> {
    let status: Status = serde_json::from_slice(data).map_err(|_| {
        CoreError::Github("GitHub CLI returned an invalid authentication status".into())
    })?;
    let accounts = status.hosts.get("github.com");
    let account = accounts.and_then(|accounts| {
        accounts
            .iter()
            .find(|account| account.active == Some(true))
            .or_else(|| accounts.first())
    });
    let authenticated = account.is_some_and(|account| account.state.as_deref() == Some("success"));
    Ok(GithubAuthStatus {
        available: true,
        authenticated,
        login: account.and_then(|account| account.login.clone()),
        source: account.and_then(|account| account.token_source.clone()),
    })
}

pub fn login() -> Result<GithubAuthStatus, CoreError> {
    let current = status()?;
    if current.authenticated {
        return Ok(current);
    }
    if !current.available {
        return Err(CoreError::Github(
            "GitHub CLI (gh) is not installed; install it to use system authentication".into(),
        ));
    }
    let output = command(&[
        "auth",
        "login",
        "--hostname",
        "github.com",
        "--web",
        "--clipboard",
        "--git-protocol",
        "https",
    ])?;
    forget_token();
    if !output.status.success() {
        return Err(CoreError::Github(
            "GitHub sign-in did not complete; retry and finish the browser authorization".into(),
        ));
    }
    status()
}

pub fn logout() -> Result<GithubAuthStatus, CoreError> {
    if environment_token().is_some() {
        return Err(CoreError::Github(
            "remove GITHUB_TOKEN or GH_TOKEN from the environment to sign out".into(),
        ));
    }
    let output = command(&["auth", "logout", "--hostname", "github.com"])?;
    forget_token();
    if !output.status.success() {
        return Err(CoreError::Github("GitHub CLI could not sign out".into()));
    }
    status()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_active_system_account_without_exposing_tokens() {
        let status = parse_status(br#"{"hosts":{"github.com":[{"state":"success","active":true,"host":"github.com","login":"example","tokenSource":"keyring"}]}}"#).unwrap();
        assert!(status.available && status.authenticated);
        assert_eq!(status.login.as_deref(), Some("example"));
        assert_eq!(status.source.as_deref(), Some("keyring"));
        assert!(!parse_status(br#"{"hosts":{}}"#).unwrap().authenticated);
    }
}
