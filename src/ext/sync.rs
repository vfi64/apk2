use std::ffi::OsString;
use std::process::ExitCode;

use serde_json::{json, Value};

use crate::core::args::workspace_args;
use crate::core::outcome::{Failure, State};
use crate::core::policy;
use crate::core::repository::Git;
use crate::core::scratch::Scratch;

pub fn command(args: impl Iterator<Item = OsString>, usage: &str) -> ExitCode {
    let (value, code) = match run(args, usage) {
        Ok(result) => (result, 0),
        Err(error) => {
            eprintln!("apk2: {}", error.message);
            let (state, code) = if matches!(error.state, State::Blocked) {
                ("BLOCKED", 3)
            } else {
                ("ERROR", 2)
            };
            (json!({"state":state,"reason":error.message}), code)
        }
    };
    println!("{value}");
    ExitCode::from(code)
}

fn run(args: impl Iterator<Item = OsString>, usage: &str) -> Result<Value, Failure> {
    let (root, identity) = workspace_args(args, usage)?;
    let git = Git::new(&root);
    let policy = policy::required(policy::head(&git, &identity)?)?.policy;
    let accepted = match policy.accepted_ref {
        Some(reference) => reference,
        None => git
            .origin_default_ref()?
            .ok_or_else(|| Failure::blocked("cannot resolve the accepted branch"))?,
    };
    git.validate_ref(&accepted)
        .map_err(|_| Failure::blocked("invalid accepted_ref"))?;
    let name = accepted
        .strip_prefix("refs/remotes/origin/")
        .filter(|name| *name != "HEAD")
        .ok_or_else(|| Failure::blocked("accepted_ref must name an origin branch"))?;
    let branch = format!("refs/heads/{name}");
    if git.symbolic_target("HEAD")?.as_deref() != Some(&branch) {
        return Err(Failure::blocked(format!("HEAD must point to {branch}")));
    }
    let before = git.commit("HEAD")?;
    let tracking = git.read_ref(&accepted)?;
    if git.is_symbolic_ref(&accepted)? {
        return Err(Failure::blocked("accepted branch is symbolic"));
    }
    let scratch = Scratch::new(&root)?;
    let snapshot = git.checkout_snapshot(scratch.path())?;
    let after = git.fetch_branch(&branch)?;
    if !git.is_ancestor(&before, &after)? {
        return Err(Failure::blocked(
            "local branch is not an ancestor of the accepted commit",
        ));
    }
    let conflicts = git.sync_conflicts(&before, &after)?;
    if !conflicts.is_empty() {
        return Err(Failure::blocked(format!(
            "checkout differs from the accepted commit: {}",
            conflicts.join(", ")
        )));
    }
    if !snapshot
        .changes(&git.checkout_snapshot(scratch.path())?)
        .is_empty()
    {
        return Err(Failure::blocked("checkout changed while preparing sync"));
    }
    let refs = git.sync_install(&branch, &accepted, &before, tracking.as_deref(), &after)?;
    Ok(
        json!({"state":"PASS","before":before,"after":after,"deleted":refs.deleted,"archived":refs.archived,"unmerged":refs.unmerged}),
    )
}
