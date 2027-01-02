use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

type ConfigValues = Vec<(Option<String>, String, String)>;

pub(super) fn supported(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            ["ini", "cfg", "conf", "config", "txt", "json"]
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

pub(super) fn merge(path: &str, current: &str, defaults: &str) -> Option<String> {
    if !supported(path) || current.contains('\0') || defaults.contains('\0') {
        return None;
    }
    if Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
    {
        return merge_json(current, defaults);
    }
    merge_text(current, defaults)
}

pub(super) fn new_settings(
    path: &str,
    current: &str,
    defaults: &str,
) -> Option<Vec<(Option<String>, String, String)>> {
    if !supported(path) || current.contains('\0') || defaults.contains('\0') {
        return None;
    }
    if Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
    {
        let current = serde_json::from_str(current.trim_start_matches('\u{feff}')).ok()?;
        let defaults = serde_json::from_str(defaults.trim_start_matches('\u{feff}')).ok()?;
        return Some(json_new_settings(&current, &defaults));
    }
    let current = parse(current)?;
    let template = parse(defaults)?;
    text_new_settings(&current, &template, defaults)
}

pub(super) fn merge_and_settings(
    path: &str,
    current: &str,
    defaults: &str,
) -> (Option<String>, Option<ConfigValues>) {
    if !supported(path) || current.contains('\0') || defaults.contains('\0') {
        return (None, None);
    }
    if Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
    {
        let current_value = serde_json::from_str(current.trim_start_matches('\u{feff}')).ok();
        let default_value = serde_json::from_str(defaults.trim_start_matches('\u{feff}')).ok();
        return match (current_value, default_value) {
            (Some(current), Some(default)) => (
                merge_json_values(&current, &default, defaults),
                Some(json_new_settings(&current, &default)),
            ),
            _ => (None, None),
        };
    }
    let current_parsed = parse(current);
    let template = parse(defaults);
    match (current_parsed, template) {
        (Some(current_parsed), Some(template)) => (
            merge_text_parsed(current, defaults, &current_parsed, &template),
            text_new_settings(&current_parsed, &template, defaults),
        ),
        _ => (None, None),
    }
}

#[test]
fn combined_merge_matches_individual_operations() {
    for (path, current, defaults) in [
        (
            "test.ini",
            "[general]\nenabled=false\n",
            "[general]\nenabled=true\nnew=1\n",
        ),
        ("test.json", r#"{"keep":false}"#, r#"{"keep":true,"new":1}"#),
        ("test.json", "{invalid", "{}"),
    ] {
        assert_eq!(
            merge_and_settings(path, current, defaults),
            (
                merge(path, current, defaults),
                new_settings(path, current, defaults)
            )
        );
    }
}

fn json_new_settings(
    current: &serde_json::Value,
    defaults: &serde_json::Value,
) -> Vec<(Option<String>, String, String)> {
    let mut result = Vec::new();
    json_settings(current, defaults, &mut Vec::new(), &mut result);
    result
}

fn text_new_settings(
    current: &BTreeMap<String, Section>,
    template: &BTreeMap<String, Section>,
    defaults: &str,
) -> Option<Vec<(Option<String>, String, String)>> {
    let mut result = Vec::new();
    let mut section = String::new();
    for line in defaults.lines() {
        if let Some(name) = header(line) {
            section = name.to_ascii_lowercase();
        }
        if let Some((key, _, _, _, _)) = assignment(line) {
            let lower = key.to_ascii_lowercase();
            if current
                .get(&section)
                .is_some_and(|section| section.entries.iter().any(|entry| entry.key == lower))
            {
                continue;
            }
            let (_, value, _, _, _) = value_parts(line)?;
            let name = template
                .get(&section)
                .and_then(|section| section.header.as_deref())
                .and_then(header)
                .map(str::to_string);
            result.push((name, key.to_string(), value.to_string()));
        }
    }
    Some(result)
}

fn json_settings(
    current: &serde_json::Value,
    defaults: &serde_json::Value,
    section: &mut Vec<String>,
    result: &mut Vec<(Option<String>, String, String)>,
) {
    let (serde_json::Value::Object(current), serde_json::Value::Object(defaults)) =
        (current, defaults)
    else {
        return;
    };
    for (key, value) in defaults {
        match current.get(key) {
            Some(existing) => {
                section.push(key.clone());
                json_settings(existing, value, section, result);
                section.pop();
            }
            None => json_new(key, value, section, result),
        }
    }
}

fn json_new(
    key: &str,
    value: &serde_json::Value,
    section: &mut Vec<String>,
    result: &mut Vec<(Option<String>, String, String)>,
) {
    if let serde_json::Value::Object(object) = value
        && !object.is_empty()
    {
        section.push(key.to_string());
        for (key, value) in object {
            json_new(key, value, section, result);
        }
        section.pop();
    } else {
        let value = match value {
            serde_json::Value::String(value) => value.clone(),
            _ => value.to_string(),
        };
        result.push((
            if section.is_empty() {
                None
            } else {
                Some(section.join("."))
            },
            key.to_string(),
            value,
        ));
    }
}

fn merge_json(current: &str, defaults: &str) -> Option<String> {
    let current: serde_json::Value =
        serde_json::from_str(current.trim_start_matches('\u{feff}')).ok()?;
    let defaults_value: serde_json::Value =
        serde_json::from_str(defaults.trim_start_matches('\u{feff}')).ok()?;
    merge_json_values(&current, &defaults_value, defaults)
}

fn merge_json_values(
    current: &serde_json::Value,
    defaults_value: &serde_json::Value,
    defaults: &str,
) -> Option<String> {
    let merged = transfer_json(current, defaults_value);
    let compact = !defaults.contains('\n');
    let output = if compact {
        serde_json::to_string(&merged).ok()?
    } else {
        let indent = defaults
            .lines()
            .find_map(|line| {
                let whitespace = line
                    .chars()
                    .take_while(|character| *character == ' ' || *character == '\t')
                    .collect::<String>();
                if whitespace.is_empty() {
                    None
                } else {
                    Some(whitespace)
                }
            })
            .unwrap_or_else(|| "  ".into());
        let formatter = serde_json::ser::PrettyFormatter::with_indent(indent.as_bytes());
        let mut bytes = Vec::new();
        let mut serializer = serde_json::Serializer::with_formatter(&mut bytes, formatter);
        serde::Serialize::serialize(&merged, &mut serializer).ok()?;
        String::from_utf8(bytes).ok()?
    };
    let ending = if defaults.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut output = if ending == "\r\n" {
        output.replace('\n', ending)
    } else {
        output
    };
    if defaults.ends_with('\n') && !output.ends_with('\n') {
        output.push_str(ending);
    }
    if defaults.starts_with('\u{feff}') {
        output.insert(0, '\u{feff}');
    }
    Some(output)
}

fn transfer_json(current: &serde_json::Value, defaults: &serde_json::Value) -> serde_json::Value {
    match (current, defaults) {
        (serde_json::Value::Object(current), serde_json::Value::Object(defaults)) => {
            let mut result = serde_json::Map::new();
            for (key, value) in defaults {
                result.insert(
                    key.clone(),
                    current
                        .get(key)
                        .map(|old| transfer_json(old, value))
                        .unwrap_or_else(|| value.clone()),
                );
            }
            for (key, value) in current {
                if !defaults.contains_key(key) {
                    result.insert(key.clone(), value.clone());
                }
            }
            serde_json::Value::Object(result)
        }
        _ => current.clone(),
    }
}

#[derive(Default)]
struct Section {
    header: Option<String>,
    entries: Vec<Entry>,
}

struct Entry {
    key: String,
    raw: String,
}

fn merge_text(current: &str, defaults: &str) -> Option<String> {
    if defaults.trim().is_empty() {
        return None;
    }
    let parsed = parse(current)?;
    let template = parse(defaults)?;
    merge_text_parsed(current, defaults, &parsed, &template)
}

fn merge_text_parsed(
    current_text: &str,
    defaults: &str,
    current: &BTreeMap<String, Section>,
    template: &BTreeMap<String, Section>,
) -> Option<String> {
    if defaults.trim().is_empty() {
        return None;
    }
    let order = section_order(current_text);
    let mut old = HashMap::new();
    let mut known = HashSet::new();
    for (name, section) in current {
        for entry in &section.entries {
            let key = (name.clone(), entry.key.clone());
            let value = value_parts(&entry.raw)?.1;
            if let Some(previous) = old.insert(key.clone(), value)
                && previous != value
            {
                return None;
            }
        }
    }
    for (name, section) in template {
        for entry in &section.entries {
            let key = (name.clone(), entry.key.clone());
            if !known.insert(key.clone()) && old.contains_key(&key) {
                return None;
            }
        }
    }
    let ending = if defaults.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut output = String::new();
    let mut section = String::new();
    let mut preserved = BTreeMap::<String, Vec<String>>::new();
    for (name, section) in current {
        for entry in &section.entries {
            let key = (name.clone(), entry.key.clone());
            if !known.contains(&key) {
                preserved
                    .entry(name.clone())
                    .or_default()
                    .push(entry.raw.clone());
            }
        }
    }
    for raw in defaults.split_inclusive('\n') {
        let line = raw
            .trim_end_matches(['\r', '\n'])
            .trim_start_matches('\u{feff}');
        if let Some(header) = header(line) {
            if let Some(entries) = preserved.remove(&section) {
                append_preserved(&mut output, &entries, ending);
            }
            section = header.to_ascii_lowercase();
        }
        if let Some((key, _, _, _, _)) = assignment(line)
            && !line.trim_start().starts_with([';', '#'])
            && !line.trim_start().starts_with("//")
        {
            let lookup = (section.clone(), key.to_ascii_lowercase());
            if let Some(value) = old.get(&lookup) {
                let (prefix, _, suffix, _, _) = value_parts(line)?;
                let rewritten = format!("{prefix}{value}{suffix}");
                let bom = if raw.starts_with('\u{feff}') {
                    "\u{feff}"
                } else {
                    ""
                };
                output.push_str(bom);
                output.push_str(&rewritten);
                if raw.ends_with('\n') {
                    output.push_str(ending);
                }
                continue;
            }
        }
        output.push_str(raw);
    }
    if let Some(entries) = preserved.remove(&section) {
        append_preserved(&mut output, &entries, ending);
    }
    if !preserved.is_empty() {
        for name in order {
            let Some(entries) = preserved.remove(&name) else {
                continue;
            };
            if !name.is_empty() {
                let header = current
                    .get(&name)
                    .and_then(|section| section.header.as_deref())
                    .unwrap_or(name.as_str());
                if !output.is_empty() && !output.ends_with('\n') {
                    output.push_str(ending);
                }
                output.push_str(ending);
                output.push_str(header);
                output.push_str(ending);
            }
            append_preserved(&mut output, &entries, ending);
        }
    }
    Some(output)
}

fn section_order(text: &str) -> Vec<String> {
    let mut order = vec![String::new()];
    for line in text.lines() {
        if let Some(name) = header(line) {
            let name = name.to_ascii_lowercase();
            if !order.contains(&name) {
                order.push(name);
            }
        }
    }
    order
}

fn append_preserved(output: &mut String, entries: &[String], ending: &str) {
    if !output.is_empty() && !output.ends_with('\n') {
        output.push_str(ending);
    }
    if !output.is_empty()
        && !output
            .lines()
            .last()
            .is_some_and(|line| header(line).is_some())
    {
        output.push_str(ending);
    }
    output.push_str("; Preserved settings not present in the new defaults");
    output.push_str(ending);
    for entry in entries {
        output.push_str(entry.trim_end_matches(['\r', '\n']));
        output.push_str(ending);
    }
}

fn parse(text: &str) -> Option<BTreeMap<String, Section>> {
    let mut sections = BTreeMap::<String, Section>::new();
    let mut name = String::new();
    sections.insert(name.clone(), Section::default());
    for raw in text.split_inclusive('\n') {
        let line = raw
            .trim_end_matches(['\r', '\n'])
            .trim_start_matches('\u{feff}');
        if let Some(value) = header(line) {
            name = value.to_ascii_lowercase();
            let section = sections.entry(name.clone()).or_default();
            if section.header.is_some() {
                return None;
            }
            section.header = Some(line.trim().to_string());
        } else if let Some((key, _, _, _, _)) = assignment(line) {
            sections
                .entry(name.clone())
                .or_default()
                .entries
                .push(Entry {
                    key: key.to_ascii_lowercase(),
                    raw: line.to_string(),
                });
        }
    }
    Some(sections)
}

fn header(line: &str) -> Option<&str> {
    line.trim()
        .strip_prefix('[')?
        .split_once(']')
        .filter(|(_, tail)| {
            tail.trim().is_empty()
                || tail.trim().starts_with([';', '#'])
                || tail.trim().starts_with("//")
        })
        .map(|(name, _)| name.trim())
}

fn assignment(line: &str) -> Option<(&str, usize, char, usize, usize)> {
    let trimmed = line.trim_start();
    if trimmed.starts_with([';', '#']) || trimmed.starts_with("//") {
        return None;
    }
    let mut quote = None;
    let mut escaped = false;
    for (index, character) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if character == '\\' && quote.is_some() {
            escaped = true;
            continue;
        }
        if matches!(character, '"' | '\'') {
            if quote == Some(character) {
                quote = None;
            } else if quote.is_none() {
                quote = Some(character);
            }
        } else if quote.is_none() && matches!(character, '=' | ':') {
            let key = line[..index].trim();
            if key.is_empty() {
                return None;
            }
            return Some((key, index, character, index, index + 1));
        }
    }
    None
}

fn value_parts(line: &str) -> Option<(&str, &str, &str, usize, usize)> {
    let (_, _, _, _, start) = assignment(line)?;
    let rest = &line[start..];
    let value_start = rest.len() - rest.trim_start().len();
    let mut quote = None;
    let mut escaped = false;
    let mut comment = rest.len();
    for (index, character) in rest.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if character == '\\' && quote.is_some() {
            escaped = true;
            continue;
        }
        if matches!(character, '"' | '\'') {
            if quote == Some(character) {
                quote = None;
            } else if quote.is_none() {
                quote = Some(character);
            }
        } else if quote.is_none()
            && (matches!(character, ';' | '#') || rest[index..].starts_with("//"))
            && (index == 0
                || rest[..index]
                    .chars()
                    .last()
                    .is_some_and(char::is_whitespace))
        {
            comment = index;
            break;
        }
    }
    let value_end = value_start + rest[value_start..comment].trim_end().len();
    let suffix_start = if value_end < comment {
        value_end
    } else {
        comment
    };
    Some((
        &line[..start + value_start],
        &line[start + value_start..start + value_end],
        &line[start + suffix_start..],
        start + value_start,
        start + value_end,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_values_into_the_new_template_order_and_comments() {
        let current = "[General]\n; user note\nEnabled=false\nOld=custom\n[Removed]\nLegacy=yes\n";
        let defaults = "[General]\n; publisher note\nCount=2\nEnabled=true ; default comment\n; added option\nNew=yes\n[New]\n; section note\nMode=auto\n";
        let merged = merge("mod.ini", current, defaults).unwrap();
        assert!(merged.starts_with("[General]\n; publisher note\nCount=2\nEnabled=false ; default comment\n; added option\nNew=yes\n"));
        assert!(!merged.contains("; user note"));
        assert!(merged.contains("; Preserved settings not present in the new defaults\nOld=custom\n[New]\n; section note\nMode=auto\n"));
        assert!(merged.contains(
            "\n[Removed]\n; Preserved settings not present in the new defaults\nLegacy=yes"
        ));
        assert_eq!(merge("mod.ini", &merged, defaults).unwrap(), merged);
    }

    #[test]
    fn preserves_unknown_values_but_not_old_formatting() {
        let current = "value=custom\nunparsed line\n";
        assert_eq!(
            merge("mod.cfg", current, "value=default\nnew=2\n").unwrap(),
            "value=custom\nnew=2\n"
        );
        assert!(merge("mod.xml", current, "value=default").is_none());
    }

    #[test]
    fn preserves_bom_and_template_line_endings() {
        let current = "enabled=false\n";
        assert_eq!(
            merge(
                "mod.ini",
                current,
                "\u{feff}; new comment\r\nenabled=true\r\n"
            )
            .unwrap(),
            "\u{feff}; new comment\r\nenabled=false\r\n"
        );
    }

    #[test]
    fn respects_quotes_inline_comments_and_duplicate_ambiguity() {
        let current = "value = \"text ; still value\" ; user comment\nurl=https://example.com/a\n";
        let defaults = "value = default ; publisher\nurl=http://old\n";
        assert_eq!(
            merge("mod.ini", current, defaults).unwrap(),
            "value = \"text ; still value\" ; publisher\nurl=https://example.com/a\n"
        );
        assert!(merge("mod.ini", "value=one\nvalue=two\n", "value=default\n").is_none());
    }

    #[test]
    fn lists_only_new_settings_in_template_order() {
        let current = "[General]\nEnabled=false\nOld=custom\n";
        let defaults = "[General]\n; comment\nCount=2\nEnabled=true\nMode=auto\n[New]\nFlag=true\n";
        assert_eq!(
            new_settings("mod.ini", current, defaults).unwrap(),
            vec![
                (Some("General".into()), "Count".into(), "2".into()),
                (Some("General".into()), "Mode".into(), "auto".into()),
                (Some("New".into()), "Flag".into(), "true".into())
            ]
        );
        assert!(
            new_settings(
                "mod.ini",
                "Enabled=false\n",
                "; template comment\nEnabled=true\n"
            )
            .unwrap()
            .is_empty()
        );
        let current = r#"{"mode":"custom","nested":{"keep":false}}"#;
        let defaults = r#"{"nested":{"keep":true,"new":2},"extra":{"flag":true},"mode":"default"}"#;
        assert_eq!(
            new_settings("mod.json", current, defaults).unwrap(),
            vec![
                (Some("nested".into()), "new".into(), "2".into()),
                (Some("extra".into()), "flag".into(), "true".into())
            ]
        );
    }

    #[test]
    fn json_uses_template_order_and_preserves_old_values() {
        let current = "{\r\n\t\"nested\": {\"keep\": false},\r\n\t\"mode\": \"custom\",\r\n\t\"list\": [1],\r\n\t\"old\": true\r\n}\r\n";
        let defaults = "{\n  \"mode\": \"default\",\n  \"nested\": {\"keep\":true,\"new\":2},\n  \"list\": [2],\n  \"extra\": true\n}\n";
        let merged = merge("mod.json", current, defaults).unwrap();
        let value: serde_json::Value = serde_json::from_str(&merged).unwrap();
        assert_eq!(value["mode"], "custom");
        assert_eq!(value["nested"]["keep"], false);
        assert_eq!(value["nested"]["new"], 2);
        assert_eq!(value["list"], serde_json::json!([1]));
        assert_eq!(value["extra"], true);
        assert_eq!(value["old"], true);
        assert!(merged.find("mode").unwrap() < merged.find("nested").unwrap());
        assert!(merged.contains("\n  \"mode\""));
        assert_eq!(merge("mod.json", &merged, defaults).unwrap(), merged);
        assert!(merge("mod.json", "{ invalid", defaults).is_none());
    }
}
