use std::path::{Path, PathBuf};

use crate::core::gate::{self, Report};
use crate::core::outcome::{Failure, State};
use crate::core::policy::Policy;
use crate::core::repository::Git;

type ChangedNote = fn(&Path, &Git<'_>, &str, &Policy) -> Result<Option<(PathBuf, String)>, Failure>;

pub struct Request {
    pub source: String,
    pub name: String,
    pub revise: bool,
    pub message: String,
}

pub struct Receipt {
    pub commit: String,
    pub outcome: &'static str,
}

pub fn run(
    mut gate_request: gate::Request,
    request: Request,
    changed_note: ChangedNote,
) -> Result<(Report, Option<Receipt>, bool), Failure> {
    let workspace = gate::resolve(&gate_request)?;
    let git = workspace.git();
    let target = proposal_ref(&git, &request)?;
    if git.is_symbolic_ref(&request.source)?
        || git.read_ref(&request.source)?.as_deref() != Some(workspace.base.as_str())
    {
        return Err(Failure::blocked(
            "source ref does not point directly to the expected base",
        ));
    }
    if git.is_symbolic_ref(&target)? {
        return Err(Failure::blocked("proposal ref is symbolic"));
    }

    let revision = if request.revise {
        let commit = git
            .read_ref(&target)?
            .ok_or_else(|| Failure::blocked("proposal to revise does not exist"))?;
        if !git.is_linear_revision(&workspace.base, &commit)? {
            return Err(Failure::blocked(
                "proposal is outside the revision chain for the expected base",
            ));
        }
        Some(commit)
    } else {
        None
    };
    let note = match &workspace.policy {
        Some(policy) => changed_note(&workspace.root, &git, &workspace.base, &policy.policy)?,
        None => None,
    };
    if let Some((path, _)) = &note {
        if !gate_request.paths.contains(path) {
            gate_request.paths.push(path.clone());
        }
    }
    let mut report = gate::check(&workspace, &gate_request)?;
    if !matches!(report.state, State::Pass) {
        return Ok((report, None, note.is_some()));
    }
    let tree = report
        .tree
        .as_deref()
        .expect("the gate returns a tree on PASS");
    if let Some((path, expected)) = &note {
        if git.note_at(tree, path)?.as_deref() != Some(expected) {
            return Err(Failure::blocked(
                "task note changed while preparing the proposal",
            ));
        }
    }
    match publish(&git, &request, &workspace.base, tree, &target, revision) {
        Ok(receipt) => Ok((report, Some(receipt), note.is_some())),
        Err(error) => {
            eprintln!("apk2: {}", error.message);
            report.state = error.state;
            Ok((report, None, note.is_some()))
        }
    }
}

fn proposal_ref(git: &Git<'_>, request: &Request) -> Result<String, Failure> {
    if !request.source.starts_with("refs/heads/") {
        return Err(Failure::blocked(
            "source ref must name a local branch under refs/heads/",
        ));
    }
    git.validate_ref(&request.source)
        .map_err(|_| Failure::blocked("invalid source ref"))?;

    let mut name = request.name.bytes();
    if !name.next().is_some_and(|byte| byte.is_ascii_alphanumeric())
        || !name.all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
    {
        return Err(Failure::blocked("invalid proposal name"));
    }
    if request.message.trim().is_empty() {
        return Err(Failure::blocked("commit message cannot be empty"));
    }
    let target = format!("refs/apk2/proposals/{}", request.name);
    git.validate_ref(&target)
        .map_err(|_| Failure::blocked("invalid proposal ref"))?;
    Ok(target)
}

fn publish(
    git: &Git<'_>,
    request: &Request,
    base: &str,
    tree: &str,
    target: &str,
    revision: Option<String>,
) -> Result<Receipt, Failure> {
    if git.is_symbolic_ref(target)? {
        return Err(Failure::blocked("proposal ref is symbolic"));
    }
    let existing = match revision {
        Some(previous) => Some(previous),
        None => git.read_ref(target)?,
    };
    let (commit, outcome) = match &existing {
        Some(commit)
            if git.matches_commit(
                commit,
                tree,
                (!request.revise).then_some(base),
                &request.message,
            )? =>
        {
            (commit.clone(), "NOOP")
        }
        Some(commit) if request.revise => {
            (git.create_commit(tree, commit, &request.message)?, "DONE")
        }
        Some(_) => {
            return Err(Failure::blocked(
                "a different proposal already exists at this name",
            ))
        }
        None => (git.create_commit(tree, base, &request.message)?, "DONE"),
    };

    if let Err(error) =
        git.publish_proposal(&request.source, base, target, &commit, existing.as_deref())
    {
        let source_now = git.read_ref(&request.source)?;
        let target_now = git.read_ref(target)?;
        if existing.as_deref() != Some(&commit) && target_now.as_deref() == Some(&commit) {
            // The subprocess failed but the commit may already be published.
            return Err(error.into());
        }
        if source_now.as_deref() != Some(base)
            || target_now != existing
            || git.is_symbolic_ref(target)?
        {
            return Err(Failure::blocked(
                "source or proposal ref changed before publication",
            ));
        }
        return Err(error.into());
    }
    Ok(Receipt { commit, outcome })
}
