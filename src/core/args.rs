use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use crate::core::outcome::Failure;
use crate::core::repository::{github_identity, Git};

pub fn resolve_root(expected_root: &Path, identity: &str) -> Result<PathBuf, Failure> {
    let root = expected_root
        .canonicalize()
        .map_err(|error| Failure::blocked(format!("invalid expected workspace root: {error}")))?;
    let working_directory = std::env::current_dir()?;
    let discovered = Git::new(&working_directory).root().map_err(|error| {
        Failure::blocked(format!("cannot discover a Git working tree: {error}"))
    })?;
    if root != discovered {
        return Err(Failure::blocked(
            "discovered Git root differs from expected workspace",
        ));
    }

    let git = Git::new(&root);
    let origin = git
        .origin()
        .map_err(|error| Failure::blocked(format!("cannot resolve origin: {error}")))?;
    if github_identity(&origin).as_deref() != Some(identity) {
        return Err(Failure::blocked(
            "unsupported origin or GitHub repository identity mismatch",
        ));
    }
    Ok(root)
}

pub fn workspace_args(
    mut args: impl Iterator<Item = OsString>,
    usage: &str,
) -> Result<(PathBuf, String), Failure> {
    let bad = || Failure::blocked(usage);
    let mut root = None;
    let mut identity = None;
    while let Some(option) = args.next() {
        let value = args.next().ok_or_else(bad)?;
        match option.to_str() {
            Some("--root") if root.is_none() => root = Some(PathBuf::from(value)),
            Some("--identity") if identity.is_none() => {
                identity = Some(value.into_string().map_err(|_| bad())?)
            }
            _ => return Err(bad()),
        }
    }
    let identity = identity.ok_or_else(bad)?;
    Ok((resolve_root(&root.ok_or_else(bad)?, &identity)?, identity))
}

pub fn is_relative_repo_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}
