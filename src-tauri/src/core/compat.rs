use std::collections::HashSet;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::catalog::Catalog;
use super::dependencies::Dependency;
use super::error::CoreError;
use super::{exclusions, paths};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Compat {
    pub id: String,
    #[serde(default)]
    pub schema: u32,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub excludes: Vec<String>,
    #[serde(default)]
    pub destinations: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub dependencies: Vec<Dependency>,
    #[serde(default)]
    pub options: Vec<OptionRule>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionRule {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub default: bool,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub destinations: std::collections::HashMap<String, String>,
}

fn error(message: impl Into<String>) -> CoreError {
    CoreError::InvalidImport(format!("compatibility file: {}", message.into()))
}

fn parse(data: &[u8]) -> Result<Compat, CoreError> {
    if data.len() > 1024 * 1024 {
        return Err(error("file exceeds 1 MB"));
    }
    let value: Compat =
        serde_json::from_slice(data).map_err(|error| self::error(error.to_string()))?;
    if value.schema != 1 {
        return Err(error("unsupported schema"));
    }
    paths::id(&value.id)?;
    let mut ids = HashSet::new();
    for option in &value.options {
        paths::id(&option.id)?;
        if !ids.insert(option.id.to_ascii_lowercase()) {
            return Err(error("duplicate option ID"));
        }
        for pattern in &option.files {
            exclusions::matching_pattern(std::slice::from_ref(pattern), "example")?;
        }
        for (path, destination) in &option.destinations {
            paths::relative(path)?;
            paths::relative(destination)?;
        }
    }
    for pattern in &value.excludes {
        exclusions::matching_pattern(std::slice::from_ref(pattern), "example")?;
    }
    for (path, destination) in &value.destinations {
        paths::relative(path)?;
        paths::relative(destination)?;
    }
    super::dependencies::validate(&value.dependencies)?;
    Ok(value)
}

const EPILOGUE: &str = include_str!("../../../compat/epilogue-vi.json");

impl Catalog {
    pub fn import_compat(&self, path: String) -> Result<String, CoreError> {
        let source = Path::new(&path);
        if !source.is_file() || fs::symlink_metadata(source)?.file_type().is_symlink() {
            return Err(error("choose a regular compatibility file"));
        }
        let data = fs::read(source)?;
        let value = parse(&data)?;
        let directory = self
            .compat_directory()
            .ok_or_else(|| error("catalog folder unavailable"))?;
        fs::create_dir_all(&directory)?;
        let target = directory.join(format!("{}.json", value.id));
        if fs::symlink_metadata(&target).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
            return Err(error("refusing to replace a symbolic link"));
        }
        let mut temporary = tempfile::NamedTempFile::new_in(&directory)?;
        use std::io::Write;
        temporary.write_all(&data)?;
        temporary
            .persist(&target)
            .map_err(|error| self::error(error.to_string()))?;
        Ok(value.id)
    }

    pub fn compat_folder(&self) -> Result<String, CoreError> {
        let directory = self
            .compat_directory()
            .ok_or_else(|| error("catalog folder unavailable"))?;
        fs::create_dir_all(&directory)?;
        let bundled = directory.join("epilogue-vi.json");
        if !bundled.exists() {
            let mut temporary = tempfile::NamedTempFile::new_in(&directory)?;
            use std::io::Write;
            temporary.write_all(EPILOGUE.as_bytes())?;
            match temporary.persist_noclobber(&bundled) {
                Ok(_) => {}
                Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(self::error(error.to_string())),
            }
        }
        directory
            .to_str()
            .map(str::to_owned)
            .ok_or_else(|| error("compatibility folder cannot be represented"))
    }

    pub(super) fn compat(&self, id: &str) -> Result<Option<Compat>, CoreError> {
        paths::id(id)?;
        let builtin = serde_json::from_str::<Compat>(EPILOGUE)
            .map_err(|error| self::error(error.to_string()))?;
        let mut found = (builtin.id.eq_ignore_ascii_case(id)).then_some(builtin);
        if let Some(directory) = self.compat_directory()
            && directory.exists()
        {
            for entry in fs::read_dir(directory)? {
                let entry = entry?;
                if !entry
                    .path()
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
                {
                    continue;
                }
                if fs::symlink_metadata(entry.path())?.file_type().is_symlink() {
                    continue;
                }
                let value = parse(&fs::read(entry.path())?)?;
                if value.id.eq_ignore_ascii_case(id) {
                    found = Some(value);
                    break;
                }
            }
        }
        Ok(found)
    }
}

pub(super) fn excluded(value: &Compat, path: &str) -> Result<bool, CoreError> {
    Ok(exclusions::matching_pattern(&value.excludes, path)?.is_some())
}
pub(super) fn destination(value: &Compat, path: &str) -> Option<String> {
    value.destinations.get(path).cloned().or_else(|| {
        value
            .destinations
            .iter()
            .find(|(pattern, _)| path.ends_with(&format!("/{pattern}")))
            .map(|(_, destination)| destination.clone())
    })
}

pub(super) fn option<'a>(
    value: &'a Compat,
    path: &str,
) -> Result<Option<&'a OptionRule>, CoreError> {
    for option in &value.options {
        if exclusions::matching_pattern(&option.files, path)?.is_some() {
            return Ok(Some(option));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_epilogue_compat_is_valid() {
        let value = parse(EPILOGUE.as_bytes()).unwrap();
        assert_eq!(value.id, "epilogue-vi");
        assert!(!value.options.is_empty());
    }
}
