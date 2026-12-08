mod checkout;
mod objects;
mod proposal;
mod proposal_read;
mod refs;
mod sync;

use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub const DEFAULT_HOOK_DENY: &[&[&str]] = &[
    &["git", "commit"],
    &["git", "push"],
    &["git", "reset"],
    &["git", "rebase"],
    &["git", "merge"],
    &["git", "cherry-pick"],
    &["git", "revert"],
    &["git", "tag"],
    &["git", "update-ref"],
    &["git", "clean"],
    &["git", "branch", "-D"],
    &["git", "branch", "-f"],
    &["gh", "pr", "merge"],
    &["gh", "release"],
    &["gh", "ruleset"],
    &["gh", "repo", "edit"],
    &["gh", "api", "-X"],
    &["gh", "api", "--method"],
];
pub const DEFAULT_HOOK_ALLOW: &[&[&str]] = &[&[
    "git",
    "push",
    "origin",
    "refs/apk2/proposals/*:refs/heads/apk2/*",
]];

pub fn is_git_push(words: &[String]) -> bool {
    matches!(words, [git, verb, ..] if git == "git" && verb == "push")
}

pub struct Git<'a> {
    directory: &'a Path,
}

impl<'a> Git<'a> {
    pub fn new(directory: &'a Path) -> Self {
        Self { directory }
    }

    fn command(&self) -> Command {
        let mut command = Command::new("git");
        command.current_dir(self.directory);
        for (key, _) in std::env::vars_os() {
            if key.as_bytes().starts_with(b"GIT_") {
                command.env_remove(key);
            }
        }
        command
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("GIT_NO_LAZY_FETCH", "1");
        command
    }

    fn output(&self, command: &mut Command, action: &str) -> io::Result<Vec<u8>> {
        Self::checked_output(command.output()?, action)
    }

    fn checked_output(output: Output, action: &str) -> io::Result<Vec<u8>> {
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(io::Error::other(format!("git {action}: {}", stderr.trim())));
        }
        Ok(output.stdout)
    }

    pub fn root(&self) -> io::Result<PathBuf> {
        let output = self.output(
            self.command().args(["rev-parse", "--show-toplevel"]),
            "rev-parse",
        )?;
        let path = output.strip_suffix(b"\n").unwrap_or(&output);
        Path::new(OsStr::from_bytes(path)).canonicalize()
    }

    pub fn origin(&self) -> io::Result<String> {
        let output = self.output(
            self.command().args(["remote", "get-url", "origin"]),
            "remote get-url",
        )?;
        let url = output.strip_suffix(b"\n").unwrap_or(&output);
        String::from_utf8(url.to_vec()).map_err(io::Error::other)
    }

    pub fn origin_default_ref(&self) -> io::Result<Option<String>> {
        Ok(self
            .symbolic_target("refs/remotes/origin/HEAD")?
            .filter(|target| {
                target.starts_with("refs/remotes/origin/") && self.commit(target).is_ok()
            }))
    }

    pub fn commit(&self, base: &str) -> io::Result<String> {
        let output = self.output(
            self.command()
                .args(["rev-parse", "--verify", &format!("{base}^{{commit}}")]),
            "rev-parse",
        )?;
        object_id(&output)
    }

    pub fn resolve_accepted_commit(&self, revision: &str) -> io::Result<String> {
        let output = self.output(
            self.command().args([
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{revision}^{{commit}}"),
            ]),
            "rev-parse",
        )?;
        object_id(&output)
    }
}

fn nul_entries(output: &[u8]) -> impl Iterator<Item = &[u8]> {
    output
        .split(|&byte| byte == 0)
        .filter(|entry| !entry.is_empty())
}

fn split_entry(entry: &[u8], separator: u8) -> io::Result<(&[u8], &[u8])> {
    let position = entry
        .iter()
        .position(|&byte| byte == separator)
        .ok_or_else(|| io::Error::other("invalid Git snapshot entry"))?;
    Ok((&entry[..position], &entry[position + 1..]))
}

pub fn is_object_id(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn object_id(output: &[u8]) -> io::Result<String> {
    let id = std::str::from_utf8(output.strip_suffix(b"\n").unwrap_or(output))
        .map_err(io::Error::other)?;
    if !is_object_id(id) {
        return Err(io::Error::other("invalid Git object ID"));
    }
    Ok(id.to_owned())
}

pub fn github_identity(url: &str) -> Option<String> {
    const PREFIXES: [&str; 4] = [
        "https://github.com/",
        "git@github.com:",
        "ssh://git@github.com/",
        "ssh://git@github.com:22/",
    ];
    let lower = url.to_ascii_lowercase();
    let prefix = PREFIXES.iter().find(|prefix| lower.starts_with(**prefix))?;
    let name = &url[prefix.len()..];
    let (owner, repo) = name.split_once('/')?;
    let valid = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
    };
    if !valid(owner) || !valid(repo) {
        return None;
    }
    let name = name.strip_suffix(".git").unwrap_or(name);
    Some(format!("github.com/{}", name.to_ascii_lowercase()))
}
