use std::fmt::Write as _;
use std::io;

use crate::repository::Git;

pub(super) fn render(git: &Git<'_>, accepted: &str) -> io::Result<String> {
    let mut view = String::from("apk2 state (remote state as of the last fetch or push)\n");
    let mut local = Vec::new();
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
        if state == "local" {
            local.push(proposal.name);
        } else {
            submitted.push(name);
        }
    }

    let actions = if !local.is_empty() {
        local
            .iter()
            .map(|name| {
                let refspec = format!("refs/apk2/proposals/{name}:refs/heads/apk2/{name}");
                let refspec = if name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
                {
                    refspec
                } else {
                    format!("'{}'", refspec.replace('\'', "'\"'\"'"))
                };
                format!(
                "Transfer proposal {} with `git push origin {refspec}` and open a pull request.",
                name.escape_debug(),
            )
            })
            .collect::<Vec<_>>()
            .join(" ")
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
