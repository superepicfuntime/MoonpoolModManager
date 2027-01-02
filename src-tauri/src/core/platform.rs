use regex::Regex;
use std::sync::LazyLock;

static RUNNER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(tequila|vodka|larp(?:[- ]more[- ]better|city)?|lmb)\b").unwrap()
});

pub fn linux_asset(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let tokens = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .collect::<Vec<_>>();
    if tokens
        .iter()
        .any(|token| matches!(*token, "windows" | "win" | "win64" | "win32"))
    {
        return false;
    }
    tokens.iter().any(|token| {
        matches!(
            *token,
            "linux" | "linux64" | "ubuntu" | "debian" | "fedora" | "archlinux" | "appimage"
        )
    }) || name.ends_with(".so")
        || name.contains("linux-")
        || name.contains("-linux")
}

pub fn linux_only(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    text.lines().any(|line| {
        if line.contains("windows")
            && ![
                "not for windows",
                "windows is not supported",
                "windows unsupported",
                "windows not supported",
            ]
            .iter()
            .any(|phrase| line.contains(phrase))
        {
            return false;
        }
        let line = line.replace(['_', '-'], " ");
        let words = line
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>();
        words.windows(2).any(|pair| {
            matches!(
                pair,
                ["linux", "only"]
                    | ["only", "linux"]
                    | ["linux", "exclusive"]
                    | ["exclusive", "linux"]
            )
        }) || (line.contains("linux")
            && (line.contains("only for")
                || line.contains("only supports")
                || line.contains("only available")
                || line.contains("not for windows")
                || line.contains("windows is not supported")))
    })
}

pub fn runners(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let pattern = &*RUNNER;
    for line in text.lines().flat_map(|line| line.split([';', ','])) {
        let lower = line.to_ascii_lowercase();
        if [
            "not tested",
            "untested",
            "unconfirmed",
            "not supported",
            "unsupported",
            "not compatible",
            "incompatible",
            "does not work",
            "doesn't work",
            "not working",
            "not available",
            "broken",
            "does not support",
        ]
        .iter()
        .any(|word| lower.contains(word))
        {
            continue;
        }
        for capture in pattern.captures_iter(line) {
            let raw = capture[1].to_ascii_lowercase();
            let name = if raw.starts_with("larp") {
                "LARP"
            } else if raw == "lmb" {
                "LMB"
            } else if raw == "tequila" {
                "Tequila"
            } else {
                "Vodka"
            };
            if !found.contains(&name) {
                found.push(name);
            }
        }
    }
    found.into_iter().map(str::to_owned).collect()
}

pub fn merge_runners(left: &[String], right: &[String]) -> Vec<String> {
    let mut runners = left.to_vec();
    for name in right {
        if !runners.iter().any(|item| item.eq_ignore_ascii_case(name)) {
            runners.push(name.clone());
        }
    }
    runners
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identifies_linux_assets_without_hiding_windows_or_generic_archives() {
        for name in [
            "mod-linux.zip",
            "mod_linux_x64.zip",
            "mod-ubuntu.zip",
            "mod.AppImage",
            "mod.so",
            "mod-x86_64-unknown-linux-gnu.zip",
        ] {
            assert!(linux_asset(name), "{name}");
        }
        for name in [
            "mod-windows.zip",
            "mod-win64.zip",
            "mod.zip",
            "linux-tools-windows.zip",
        ] {
            assert!(!linux_asset(name), "{name}");
        }
    }
    #[test]
    fn parses_explicit_runner_mentions_but_not_negative_claims() {
        assert_eq!(
            runners("Tested on Tequila and LMB.\nNot tested on Vodka.\nLARP More Better: works."),
            ["Tequila", "LMB", "LARP"]
        );
        assert!(runners("VISE is required; Windows only.").is_empty());
        assert!(linux_only("Linux-only build"));
        assert!(linux_only("Only for Linux"));
        assert!(!linux_only("Windows and Linux builds"));
    }
}
