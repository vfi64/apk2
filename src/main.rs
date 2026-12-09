mod core;
mod ext;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use crate::core::gate::{self, Report, Request};
use crate::core::outcome::{Failure, State};
use crate::core::proposal;
use crate::ext::{hook, init, sync, task_note};

const COMMANDS: &[&str] = &[
    "gate",
    "propose",
    "task check",
    "task view",
    "task decide",
    "init",
    "hook claude",
    "sync",
];

const USAGE: &str =
    "usage: apk2 gate --root ROOT --identity github.com/OWNER/REPO --base COMMIT --path PATH [--path PATH ...] [--check NAME ...] [--protected-change] [-- /absolute/checker [ARG ...]]\n       apk2 propose --root ROOT --identity github.com/OWNER/REPO --base COMMIT --source-ref REF --proposal NAME --message TEXT --path PATH [--revise] [--path PATH ...] [--check NAME ...] [--protected-change] [-- /absolute/checker [ARG ...]]";

const INIT_USAGE: &str = "usage: apk2 init --root ROOT --identity github.com/OWNER/REPO";

const SYNC_USAGE: &str = "usage: apk2 sync --root ROOT --identity github.com/OWNER/REPO";

const HOOK_USAGE: &str = "usage: apk2 hook claude";

const TASK_USAGE: &str = "usage: apk2 task check [--root ROOT] [--identity github.com/OWNER/REPO] [--note PATH] [--accepted-at REF]\n       apk2 task view [--root ROOT] [--identity github.com/OWNER/REPO] [--note PATH] [--accepted-at REF]\n       apk2 task decide [--root ROOT] [--identity github.com/OWNER/REPO] [--note PATH] (--decision TEXT --reason TEXT --by OWNER_LOGIN|agent --evidence TEXT [--supersedes LINE] [--next TEXT] | --next TEXT)";

fn request(
    mut args: impl Iterator<Item = OsString>,
    is_proposal: bool,
) -> Result<(Request, Option<proposal::Request>), Failure> {
    let invalid = || Failure::blocked(USAGE);

    let mut root = None;
    let mut identity = None;
    let mut base = None;
    let mut source = None;
    let mut name = None;
    let mut message = None;
    let mut paths = Vec::new();
    let mut checks = Vec::new();
    let mut checker = None;
    let mut protected_change = false;
    let mut revise = false;
    while let Some(option) = args.next() {
        if option == "--" {
            checker = Some(PathBuf::from(args.next().ok_or_else(invalid)?));
            break;
        }
        if option == "--protected-change" && !protected_change {
            protected_change = true;
            continue;
        }
        if option == "--revise" && is_proposal && !revise {
            revise = true;
            continue;
        }
        let value = args.next().ok_or_else(invalid)?;
        match option.to_str() {
            Some("--root") if root.is_none() => root = Some(PathBuf::from(value)),
            Some("--identity") if identity.is_none() => {
                identity = Some(value.into_string().map_err(|_| invalid())?)
            }
            Some("--base") if base.is_none() => {
                base = Some(value.into_string().map_err(|_| invalid())?)
            }
            Some("--source-ref") if is_proposal && source.is_none() => {
                source = Some(value.into_string().map_err(|_| invalid())?)
            }
            Some("--proposal") if is_proposal && name.is_none() => {
                name = Some(value.into_string().map_err(|_| invalid())?)
            }
            Some("--message") if is_proposal && message.is_none() => {
                message = Some(value.into_string().map_err(|_| invalid())?)
            }
            Some("--check") => checks.push(value.into_string().map_err(|_| invalid())?),
            Some("--path") => paths.push(PathBuf::from(value)),
            _ => return Err(invalid()),
        }
    }
    if paths.is_empty()
        || checker
            .as_ref()
            .is_some_and(|path| !path.is_absolute() || !checks.is_empty())
    {
        return Err(invalid());
    }

    let gate = Request {
        root: root.ok_or_else(invalid)?,
        identity: identity.ok_or_else(invalid)?,
        base: base.ok_or_else(invalid)?,
        paths,
        checker,
        checks,
        protected_change,
        checker_args: args.collect(),
    };
    let proposal = if is_proposal {
        Some(proposal::Request {
            source: source.ok_or_else(invalid)?,
            name: name.ok_or_else(invalid)?,
            revise,
            message: message.ok_or_else(invalid)?,
        })
    } else {
        None
    };
    Ok((gate, proposal))
}

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let command = args.next();
    if command.as_ref().is_some_and(|command| command == "--help") {
        println!(
            "apk2 commands: {}\n{USAGE}\n{TASK_USAGE}\n{INIT_USAGE}\n{HOOK_USAGE}\n{SYNC_USAGE}",
            COMMANDS.join(", ")
        );
        return ExitCode::SUCCESS;
    }
    if command.as_deref() == Some(std::ffi::OsStr::new("task")) {
        return task_note::command(args, TASK_USAGE);
    }
    if command.as_deref() == Some(std::ffi::OsStr::new("init")) {
        return init::command(args, INIT_USAGE);
    }
    if command.as_deref() == Some(std::ffi::OsStr::new("hook")) {
        if args.next().is_some_and(|adapter| adapter == "claude") && args.next().is_none() {
            return hook::claude();
        }
        eprintln!("{HOOK_USAGE}");
        return ExitCode::from(2);
    }
    if command.as_ref().is_some_and(|command| command == "sync") {
        return sync::command(args, SYNC_USAGE);
    }
    let is_proposal = command.as_ref().is_some_and(|value| value == "propose");
    let result = if is_proposal || command.as_ref().is_some_and(|value| value == "gate") {
        request(args, is_proposal).and_then(|(request, proposal)| match proposal {
            Some(proposal) => proposal::run(request, proposal, task_note::changed_note),
            None => gate::run(request).map(|report| (report, None, false)),
        })
    } else {
        Err(Failure::blocked(USAGE))
    };
    let (report, receipt, note_included) = match result {
        Ok(result) => result,
        Err(failure) => {
            eprintln!("apk2: {}", failure.message);
            (
                Report {
                    state: failure.state,
                    base: None,
                    tree: None,
                    policy: None,
                    checks: Vec::new(),
                    protected_change: false,
                },
                None,
                false,
            )
        }
    };

    let (name, code) = match report.state {
        State::Pass => ("PASS", 0),
        State::Rejected => ("REJECTED", 1),
        State::Error => ("ERROR", 2),
        State::Blocked => ("BLOCKED", 3),
    };
    let mut json = serde_json::json!({"state": name, "base": report.base, "tree": report.tree,
        "policy": report.policy, "checks": report.checks});
    if is_proposal {
        json["note_included"] = serde_json::json!(note_included);
        json["commit"] = serde_json::json!(receipt.as_ref().map(|value| &value.commit));
        json["outcome"] = serde_json::json!(receipt.as_ref().map(|value| value.outcome));
    }
    if report.protected_change {
        json["protected_change"] = serde_json::json!(true);
    }
    println!("{json}");
    ExitCode::from(code)
}
