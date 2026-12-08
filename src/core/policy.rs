use std::path::Path;

use serde::Deserialize;

use crate::core::args::is_relative_repo_path;
use crate::core::outcome::Failure;
use crate::core::repository::Git;

const PATH: &str = ".apk2/policy.toml";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    schema: u32,
    pub identity: String,
    pub note: Option<String>,
    pub accepted_ref: Option<String>,
    pub protected: Vec<String>,
    #[serde(default)]
    pub checks: toml::map::Map<String, toml::Value>,
    pub hook: Hook,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub run: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hook {
    pub deny: Vec<Vec<String>>,
    pub allow: Vec<Vec<String>>,
}

pub struct Loaded {
    pub blob: String,
    pub policy: Policy,
    pub checks: Vec<(String, Vec<String>)>,
}

pub fn load(git: &Git<'_>, commit: &str, identity: &str) -> Result<Option<Loaded>, Failure> {
    let Some((blob, bytes)) = git
        .blob_at(commit, PATH)
        .map_err(|error| invalid(1, "policy", error))?
    else {
        return Ok(None);
    };
    let text = std::str::from_utf8(&bytes).map_err(|error| invalid(1, "policy", error))?;
    let policy: Policy = toml::from_str(text).map_err(|error| {
        let line = error.span().map_or(1, |span| {
            text[..span.start].lines().count().max(1)
                + usize::from(text[..span.start].ends_with('\n'))
        });
        invalid(line, "policy", error.message())
    })?;
    let line = |name: &str| {
        text.lines()
            .position(|line| line.trim_start().starts_with(name))
            .map_or(1, |index| index + 1)
    };
    if policy.schema != 1 {
        return Err(invalid(line("schema"), "schema", "expected schema 1"));
    }
    if policy.identity != identity {
        return Err(invalid(
            line("identity"),
            "identity",
            "does not match the repository identity",
        ));
    }
    for (field, paths) in [
        ("protected", policy.protected.as_slice()),
        ("note", policy.note.as_slice()),
    ] {
        if paths
            .iter()
            .any(|path| !is_relative_repo_path(Path::new(path)))
        {
            return Err(invalid(
                line(field),
                field,
                "expected a relative repository path",
            ));
        }
    }
    if policy
        .hook
        .allow
        .iter()
        .chain(&policy.hook.deny)
        .any(|pattern| pattern.is_empty() || pattern.iter().any(String::is_empty))
    {
        return Err(invalid(
            line("[hook]"),
            "hook",
            "patterns need nonempty words",
        ));
    }
    let mut checks = Vec::new();
    for (name, value) in &policy.checks {
        let field = format!("checks.{name}.run");
        let line = line(&format!("[checks.{name}]"));
        let check: Check = value
            .clone()
            .try_into()
            .map_err(|error: toml::de::Error| invalid(line, &field, error.message()))?;
        if check.run.first().is_none_or(String::is_empty) {
            return Err(invalid(line, &field, "expected a nonempty argv"));
        }
        if check.run[0].contains('/') && !Path::new(&check.run[0]).is_absolute() {
            return Err(invalid(
                line,
                &field,
                "checker must be absolute or a name from PATH",
            ));
        }
        checks.push((name.clone(), check.run));
    }
    Ok(Some(Loaded {
        blob,
        policy,
        checks,
    }))
}

pub fn head(git: &Git<'_>, identity: &str) -> Result<Option<Loaded>, Failure> {
    let commit = git
        .commit("HEAD")
        .map_err(|error| invalid(1, "HEAD", error))?;
    load(git, &commit, identity)
}

pub fn required(value: Option<Loaded>) -> Result<Loaded, Failure> {
    value.ok_or_else(missing)
}

pub fn missing() -> Failure {
    invalid(1, "policy", "missing from the selected commit")
}

fn invalid(line: usize, field: &str, message: impl std::fmt::Display) -> Failure {
    Failure::blocked(format!("{PATH}:{line}: {field}: {message}"))
}
