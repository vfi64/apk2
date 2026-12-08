use std::fmt::Write as _;
use std::io;

use crate::core::repository::Git;

pub(super) fn render(git: &Git<'_>, accepted: &str) -> io::Result<String> {
    let mut view = String::from("apk2 state (remote state as of the last fetch or push)\n");
    let mut pending_transfer = Vec::new();
    let mut submitted = Vec::new();
    let mut merged = Vec::new();

    for proposal in git.proposal_refs()? {
        let name = proposal.name.escape_debug().to_string();
        let commit = proposal.commit;
        if git.is_ancestor(&commit, accepted)? {
            writeln!(view, "- {name}: merged ({commit})").expect("writing to String");
            merged.push(name);
            continue;
        }
        let state = match proposal.transferred {
            None => "local",
            Some(remote) if remote == commit => "transferred",
            Some(_) => "remote-differs",
        };
        let mut paths = git.proposal_worktree_differences(&commit)?;
        let worktree = if paths.is_empty() {
            "matches".to_owned()
        } else {
            if paths.len() > 5 {
                paths.truncate(5);
                paths.push("…".to_owned());
            }
            format!("differs ({})", paths.join(", "))
        };
        writeln!(view, "- {name}: {state}, worktree {worktree} ({commit})")
            .expect("writing to String");
        if state == "transferred" {
            submitted.push(name);
        } else {
            pending_transfer.push(transfer_action(&proposal.name, state == "remote-differs"));
        }
    }

    let actions = if !pending_transfer.is_empty() {
        pending_transfer.join(" ")
    } else if !submitted.is_empty() {
        submitted.iter().map(|name| format!(
            "Proposal {name} is submitted and waits for the owner's review and merge. Do not submit it again. Change it only with `apk2 propose --revise` and the name {name}."
        )).collect::<Vec<_>>().join(" ")
    } else if !merged.is_empty() {
        format!("Run `apk2 sync`. Merged proposals: {}.", merged.join(", "))
    } else {
        "Follow the note's next step.".to_owned()
    };
    writeln!(view, "Next action: {actions}\n").expect("writing to String");
    Ok(view)
}

fn transfer_action(name: &str, revised: bool) -> String {
    let refspec = format!("refs/apk2/proposals/{name}:refs/heads/apk2/{name}");
    let refspec = if name
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
    {
        refspec
    } else {
        format!("'{}'", refspec.replace('\'', "'\"'\"'"))
    };
    let name = name.escape_debug();
    if revised {
        format!(
            "Proposal {name} has a revision that is not transferred yet. Transfer it with `git push origin {refspec}`. The open pull request then shows the revision."
        )
    } else {
        format!(
            "Transfer proposal {name} with `git push origin {refspec}` and open a pull request."
        )
    }
}
