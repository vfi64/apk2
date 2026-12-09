use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::process::ExitCode;

use crate::core::outcome::{Failure, State};
use crate::core::repository::{Git, DEFAULT_HOOK_ALLOW, DEFAULT_HOOK_DENY};

const NOTE: &str = "# Task\n\n## Goal and acceptance\n- Record a verifiable acceptance criterion.\n\n## Decisions\n| Decision | Reason | Decided by | Evidence |\n| --- | --- | --- | --- |\n| none so far | none so far | none so far | none so far |\n\n## Scope of approval\nAllowed:\n- Inspect the repository and ask for approval.\nNot allowed:\n- Merge a pull request.\n\n## Next step\n- Ask the owner for the first task.\n";
const RULES: &str = "# Agent rules\n\n- Start with `apk2 task view`.\n- Record each owner decision as it is made with `apk2 task decide`.\n- Submit changes only through `apk2 propose`.\n- Transfer a proposal only with `git push origin refs/apk2/proposals/NAME:refs/heads/apk2/NAME`.\n- Leave merges to the owner.\n- Write the next step without a pull request number.\n- To change an open proposal, use `apk2 propose --revise` with the same name.\n- After the owner merges, run `apk2 sync` before further work.\n- The `apk2 state` section of `apk2 task view` takes precedence over the note's next step.\n- When an owner decision replaces an earlier one, use `apk2 task decide --supersedes LINE`.\n- Use the owner's login in `--by` only for what the owner said; record your own assumptions with `--by agent`.\n";
const IGNORE: &str = "__pycache__/\n*.pyc\n.DS_Store\n";
const SETTINGS: &str = "{\n  \"hooks\": {\n    \"PreToolUse\": [{\"matcher\": \"Bash\", \"hooks\": [{\"type\": \"command\", \"command\": \"apk2 hook claude || exit 2\"}]}]\n  }\n}\n";

pub fn command(args: impl Iterator<Item = OsString>, usage: &str) -> ExitCode {
    let mut created = Vec::new();
    let mut skipped = Vec::new();
    let (state, code) = match run(args, usage, &mut created, &mut skipped) {
        Ok(()) => {
            eprintln!("apk2: Point AGENTS.md or CLAUDE.md to .apk2/AGENT_RULES.md.");
            ("PASS", 0)
        }
        Err(error) => {
            eprintln!("apk2: {}", error.message);
            if matches!(error.state, State::Blocked) {
                ("BLOCKED", 3)
            } else {
                ("ERROR", 2)
            }
        }
    };
    println!(
        "{}",
        serde_json::json!({"state": state, "created": created, "skipped": skipped})
    );
    ExitCode::from(code)
}

fn run(
    args: impl Iterator<Item = OsString>,
    usage: &str,
    created: &mut Vec<&'static str>,
    skipped: &mut Vec<&'static str>,
) -> Result<(), Failure> {
    let (root, identity) = crate::core::args::workspace_args(args, usage)?;
    let git = Git::new(&root);
    let mut policy = format!(
        "schema = 1\nidentity = {}\nnote = \"TASK.md\"\n",
        toml::Value::String(identity)
    );
    if let Some(reference) = git.origin_default_ref()? {
        policy.push_str(&format!(
            "accepted_ref = {}\n",
            toml::Value::String(reference)
        ));
    }
    policy.push_str(
        "protected = [\".apk2/\", \".claude/settings.json\", \".github/workflows/\"]\n\n[hook]\n",
    );
    for (field, patterns) in [("deny", DEFAULT_HOOK_DENY), ("allow", DEFAULT_HOOK_ALLOW)] {
        let value = toml::Value::try_from(patterns).map_err(io::Error::other)?;
        policy.push_str(&format!("{field} = {value}\n"));
    }
    for dir in [".apk2", ".claude"] {
        let dir = root.join(dir);
        match fs::create_dir(&dir) {
            Ok(()) => {}
            Err(error)
                if error.kind() == io::ErrorKind::AlreadyExists
                    && fs::symlink_metadata(&dir)?.is_dir() => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                return Err(Failure::blocked(format!(
                    "expected a real directory at {}",
                    dir.display()
                )))
            }
            Err(error) => return Err(error.into()),
        }
    }
    for (path, text) in [
        (".apk2/policy.toml", policy.as_str()),
        ("TASK.md", NOTE),
        (".apk2/AGENT_RULES.md", RULES),
        (".claude/settings.json", SETTINGS),
        (".gitignore", IGNORE),
    ] {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join(path))
        {
            Ok(mut file) => {
                file.write_all(text.as_bytes())?;
                created.push(path);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => skipped.push(path),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}
