use std::collections::{HashMap, HashSet};
use std::path::Path;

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

#[derive(Default)]
struct Section {
    name: String,
    header: Option<usize>,
    comments: Vec<String>,
    entries: Vec<Entry>,
    end: usize,
}

struct Entry {
    key: Option<String>,
    line: usize,
    comments: Vec<String>,
    raw: String,
}

struct Document {
    lines: Vec<String>,
    sections: Vec<Section>,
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
    let current_doc = parse(current);
    let defaults_doc = parse(defaults);
    if defaults_doc
        .sections
        .iter()
        .all(|section| section.entries.is_empty() && section.comments.is_empty())
    {
        return None;
    }
    let mut insertions: HashMap<usize, Vec<String>> = HashMap::new();
    let mut appended = Vec::new();
    let ending = if current.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut global_comments = HashSet::new();
    for section in &current_doc.sections {
        for comment in &section.comments {
            global_comments.insert(normalize(comment));
        }
        for entry in &section.entries {
            for comment in &entry.comments {
                global_comments.insert(normalize(comment));
            }
            if entry.key.is_none() {
                global_comments.insert(normalize(&entry.raw));
            }
        }
    }
    for default in &defaults_doc.sections {
        let existing = current_doc
            .sections
            .iter()
            .find(|section| section.name == default.name);
        if let Some(existing) = existing {
            let mut known_comments = existing
                .comments
                .iter()
                .map(|comment| normalize(comment))
                .collect::<HashSet<_>>();
            for entry in &existing.entries {
                for comment in &entry.comments {
                    known_comments.insert(normalize(comment));
                }
                if entry.key.is_none() {
                    known_comments.insert(normalize(&entry.raw));
                }
            }
            for comment in &default.comments {
                if known_comments.insert(normalize(comment)) {
                    let at = existing.header.unwrap_or(0);
                    insertions.entry(at).or_default().push(comment.clone());
                }
            }
            for entry in &default.entries {
                if let Some(key) = &entry.key {
                    if let Some(found) = existing
                        .entries
                        .iter()
                        .find(|item| item.key.as_ref() == Some(key))
                    {
                        for comment in &entry.comments {
                            if known_comments.insert(normalize(comment)) {
                                insertions
                                    .entry(found.line.saturating_sub(found.comments.len()))
                                    .or_default()
                                    .push(comment.clone());
                            }
                        }
                    } else {
                        let additions = insertions.entry(existing.end).or_default();
                        for comment in &entry.comments {
                            if known_comments.insert(normalize(comment)) {
                                additions.push(comment.clone());
                            }
                        }
                        additions.push(entry.raw.clone());
                    }
                } else if comment(entry.raw.trim()).is_some()
                    && known_comments.insert(normalize(&entry.raw))
                {
                    insertions
                        .entry(existing.end)
                        .or_default()
                        .push(entry.raw.clone());
                }
            }
        } else {
            let mut section_lines = Vec::new();
            if let Some(header) = default.header {
                for comment in &default.comments {
                    if global_comments.insert(normalize(comment)) {
                        section_lines.push(comment.clone());
                    }
                }
                section_lines.push(defaults_doc.lines[header].clone());
            } else {
                for comment in &default.comments {
                    if global_comments.insert(normalize(comment)) {
                        section_lines.push(comment.clone());
                    }
                }
            }
            for entry in &default.entries {
                for comment in &entry.comments {
                    if global_comments.insert(normalize(comment)) {
                        section_lines.push(comment.clone());
                    }
                }
                if entry.key.is_some()
                    || comment(entry.raw.trim()).is_some()
                        && global_comments.insert(normalize(&entry.raw))
                {
                    section_lines.push(entry.raw.clone());
                }
            }
            if !section_lines.is_empty() {
                if !appended.is_empty() || !current_doc.lines.is_empty() {
                    appended.push(String::new());
                }
                appended.extend(section_lines);
            }
        }
    }
    if insertions.is_empty() && appended.is_empty() {
        return Some(current.to_string());
    }
    let mut output = String::new();
    if current.starts_with('\u{feff}') {
        output.push('\u{feff}');
    }
    for (index, line) in current_doc.lines.iter().enumerate() {
        if let Some(additions) = insertions.remove(&index) {
            for addition in additions {
                append_line(&mut output, &addition, ending);
            }
        }
        output.push_str(if index == 0 {
            line.trim_start_matches('\u{feff}')
        } else {
            line
        });
    }
    if let Some(additions) = insertions.remove(&current_doc.lines.len()) {
        for addition in additions {
            if !output.is_empty() && !output.ends_with('\n') {
                output.push_str(ending);
            }
            append_line(&mut output, &addition, ending);
        }
    }
    for addition in appended {
        if !output.is_empty() && !output.ends_with('\n') {
            output.push_str(ending);
        }
        append_line(&mut output, &addition, ending);
    }
    Some(output)
}

fn merge_json(current: &str, defaults: &str) -> Option<String> {
    let mut current_value: serde_json::Value =
        serde_json::from_str(current.trim_start_matches('\u{feff}')).ok()?;
    let defaults: serde_json::Value =
        serde_json::from_str(defaults.trim_start_matches('\u{feff}')).ok()?;
    if !add_json_defaults(&mut current_value, &defaults) {
        return Some(current.to_string());
    }
    let ending = if current.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let indent = current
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
    serde::Serialize::serialize(&current_value, &mut serializer).ok()?;
    let mut output = String::from_utf8(bytes).ok()?;
    if ending == "\r\n" {
        output = output.replace('\n', ending);
    }
    if current.ends_with('\n') {
        output.push_str(ending);
    }
    if current.starts_with('\u{feff}') {
        output.insert(0, '\u{feff}');
    }
    Some(output)
}

fn add_json_defaults(current: &mut serde_json::Value, defaults: &serde_json::Value) -> bool {
    match (current, defaults) {
        (serde_json::Value::Object(current), serde_json::Value::Object(defaults)) => {
            let mut changed = false;
            for (key, value) in defaults {
                if let Some(existing) = current.get_mut(key) {
                    changed |= add_json_defaults(existing, value);
                } else {
                    current.insert(key.clone(), value.clone());
                    changed = true;
                }
            }
            changed
        }
        _ => false,
    }
}

fn parse(text: &str) -> Document {
    let lines = text
        .split_inclusive('\n')
        .map(str::to_string)
        .collect::<Vec<_>>();
    let mut sections = vec![Section {
        name: String::new(),
        ..Section::default()
    }];
    let mut pending = Vec::new();
    for (index, raw) in lines.iter().enumerate() {
        let line = raw
            .trim_end_matches(['\r', '\n'])
            .trim_start_matches('\u{feff}');
        let trimmed = line.trim();
        if let Some(header) = trimmed
            .strip_prefix('[')
            .and_then(|header| header.split_once(']'))
            .filter(|(_, tail)| tail.trim().is_empty() || comment(tail.trim()).is_some())
        {
            if sections.len() == 1 && sections[0].entries.is_empty() && sections[0].header.is_none()
            {
                sections.pop();
            } else {
                sections.last_mut().unwrap().end = index;
            }
            sections.push(Section {
                name: header.0.trim().to_ascii_lowercase(),
                header: Some(index),
                comments: std::mem::take(&mut pending),
                end: index + 1,
                ..Section::default()
            });
        } else if let Some(comment) = comment(trimmed) {
            if !comment.trim().is_empty() {
                pending.push(raw.clone());
            }
        } else if trimmed.is_empty() {
            if !pending.is_empty() {
                for raw in pending.drain(..) {
                    sections.last_mut().unwrap().entries.push(Entry {
                        key: None,
                        line: index,
                        comments: Vec::new(),
                        raw,
                    });
                }
            }
        } else {
            let key = trimmed
                .split_once(['=', ':'])
                .map(|(key, _)| key.trim().to_ascii_lowercase())
                .filter(|key| !key.is_empty());
            sections.last_mut().unwrap().entries.push(Entry {
                key,
                line: index,
                comments: std::mem::take(&mut pending),
                raw: raw.clone(),
            });
        }
        sections.last_mut().unwrap().end = index + 1;
    }
    for raw in pending {
        let end = lines.len();
        sections.last_mut().unwrap().entries.push(Entry {
            key: None,
            line: end,
            comments: Vec::new(),
            raw,
        });
    }
    Document { lines, sections }
}

fn comment(line: &str) -> Option<&str> {
    line.strip_prefix(';')
        .or_else(|| line.strip_prefix('#'))
        .or_else(|| line.strip_prefix("//"))
}

fn normalize(value: &str) -> String {
    let line = value.trim().trim_start_matches('\u{feff}');
    comment(line)
        .unwrap_or(line)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn append_line(output: &mut String, line: &str, ending: &str) {
    output.push_str(line.trim_end_matches(['\r', '\n']));
    output.push_str(ending);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_new_settings_and_comments_without_changing_user_values() {
        let current = "[General]\r\n; user note\r\nEnabled=false\r\n";
        let defaults = "[General]\n; publisher note\nEnabled=true\n; added option\nCount=2\n[New]\n; section note\nMode=auto\n";
        let merged = merge("mod.ini", current, defaults).unwrap();
        assert!(merged.contains("; user note\r\nEnabled=false"));
        assert!(
            merged.contains("; publisher note\r\n; user note")
                || merged.contains("; user note\r\n; publisher note")
        );
        assert!(merged.contains("; added option\r\nCount=2"));
        assert!(merged.contains("[New]\r\n; section note\r\nMode=auto"));
        assert!(!merged.contains("Enabled=true"));
        assert_eq!(merge("mod.ini", &merged, defaults).unwrap(), merged);
    }

    #[test]
    fn preserves_unknown_lines_and_does_not_merge_unsupported_formats() {
        let current = "value=custom\nunparsed line\n";
        let defaults = "value=default\nnew=2\n";
        assert_eq!(
            merge("mod.cfg", current, defaults).unwrap(),
            "value=custom\nunparsed line\nnew=2\n"
        );
        assert!(merge("mod.xml", current, defaults).is_none());
        assert_eq!(
            merge(
                "mod.cfg",
                current,
                "value=default\nunrecognized default line\n"
            )
            .unwrap(),
            current
        );
    }

    #[test]
    fn preserves_a_utf8_bom_before_inserted_comments() {
        let current = "\u{feff}enabled=false\n";
        let defaults = "; new comment\nenabled=true\n";
        assert_eq!(
            merge("mod.ini", current, defaults).unwrap(),
            "\u{feff}; new comment\nenabled=false\n"
        );
    }

    #[test]
    fn merges_missing_json_keys_recursively_without_replacing_values() {
        let current = "{\r\n\t\"mode\": \"custom\",\r\n\t\"nested\": {\"keep\": false},\r\n\t\"list\": [1]\r\n}\r\n";
        let defaults =
            r#"{"mode":"default","nested":{"keep":true,"new":2},"list":[2],"extra":true}"#;
        let merged = merge("mod.json", current, defaults).unwrap();
        let value: serde_json::Value = serde_json::from_str(&merged).unwrap();
        assert_eq!(value["mode"], "custom");
        assert_eq!(value["nested"]["keep"], false);
        assert_eq!(value["nested"]["new"], 2);
        assert_eq!(value["list"], serde_json::json!([1]));
        assert_eq!(value["extra"], true);
        assert!(merged.contains("\r\n\t\"mode\""));
        assert_eq!(merge("mod.json", &merged, defaults).unwrap(), merged);
        assert!(merge("mod.json", "{ invalid", defaults).is_none());
    }
}
