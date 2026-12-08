mod files;
mod parse;

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use self::files::{json_string, print_status, read_note, render_note, replace_note, update_note};
use self::parse::validate;
use crate::gate::{Failure, State};
use crate::policy;
use crate::repository::{github_identity, Git};

const DEFAULT_ACCEPTED: &str = "refs/remotes/origin/HEAD";
const VIEW_LIMIT: usize = 16_000;
const GOAL: &str = "Goal and acceptance";
const DECISIONS: &str = "Decisions";
const SCOPE: &str = "Scope of approval";
const NEXT: &str = "Next step";
const SECTIONS: [&str; 4] = [GOAL, DECISIONS, SCOPE, NEXT];
const COLUMNS: [&str; 4] = ["Decision", "Reason", "Decided by", "Evidence"];
const NO_DECISION: [&str; 4] = ["none so far"; 4];

enum Mode {
    Check(Option<String>),
    View(Option<String>),
    Decide {
        cells: [String; 4],
        next: Option<String>,
    },
}

struct Request {
    mode: Mode,
    root: Option<PathBuf>,
    identity: Option<String>,
    note: Option<PathBuf>,
}

struct Violation {
    line: usize,
    field: &'static str,
    problem: &'static str,
}

impl Violation {
    fn new(line: usize, field: &'static str, problem: &'static str) -> Self {
        Self {
            line,
            field,
            problem,
        }
    }
}

#[derive(Clone, Copy)]
struct Line<'a> {
    number: usize,
    start: usize,
    text: &'a str,
    ending: &'a str,
}

impl Line<'_> {
    fn end(&self) -> usize {
        self.start + self.text.len()
    }
}

#[derive(Clone, Copy)]
struct Item<'a> {
    line: Line<'a>,
    start: usize,
    text: &'a str,
}

struct Decision<'a> {
    line: Line<'a>,
    cells: [&'a str; 4],
}

struct Section<'a> {
    heading: usize,
    lines: Vec<Line<'a>>,
}

struct Note<'a> {
    goals: Vec<Item<'a>>,
    decisions: Vec<Decision<'a>>,
    allowed: Vec<Item<'a>>,
    forbidden: Vec<Item<'a>>,
    next: Item<'a>,
}

enum TaskError {
    Invalid(Vec<Violation>),
    Failure(Failure),
}

impl From<Failure> for TaskError {
    fn from(failure: Failure) -> Self {
        Self::Failure(failure)
    }
}

impl From<io::Error> for TaskError {
    fn from(error: io::Error) -> Self {
        Failure::from(error).into()
    }
}

enum TaskOutput {
    Checked,
    View(String),
    Decision(usize),
}

pub fn command(mut args: impl Iterator<Item = OsString>, usage: &str) -> ExitCode {
    let action = args.next();
    let decide = action.as_deref() == Some(OsStr::new("decide"));
    let request = match parse_args(action.as_deref(), args, usage) {
        Ok(request) => request,
        Err(failure) => {
            eprintln!("apk2: {}", failure.message);
            print_status("BLOCKED", "null", decide, &[]);
            return ExitCode::from(3);
        }
    };
    let location = locate(&request);
    let note_path = location
        .as_ref()
        .map(|(_, note, _)| note)
        .ok()
        .or(request.note.as_ref());
    let note_name = note_path.map(|path| path.to_string_lossy().into_owned());
    let note_json = note_name
        .as_deref()
        .map_or_else(|| "null".to_owned(), json_string);
    match location
        .map_err(TaskError::from)
        .and_then(|(root, note, accepted)| {
            execute(&request.mode, &root, &note, accepted.as_deref())
        }) {
        Ok(TaskOutput::Checked) => {
            print_status("PASS", &note_json, false, &[]);
            ExitCode::SUCCESS
        }
        Ok(TaskOutput::View(view)) => {
            print!("{view}");
            ExitCode::SUCCESS
        }
        Ok(TaskOutput::Decision(line)) => {
            println!("{{\"state\":\"PASS\",\"note\":{note_json},\"decision_line\":{line}}}");
            ExitCode::SUCCESS
        }
        Err(TaskError::Invalid(violations)) => {
            for violation in &violations {
                eprintln!(
                    "apk2: {}:{}: {}: {}",
                    note_name.as_deref().unwrap_or("note").escape_debug(),
                    violation.line,
                    violation.field,
                    violation.problem
                );
            }
            print_status("REJECTED", &note_json, decide, &violations);
            ExitCode::from(1)
        }
        Err(TaskError::Failure(failure)) => {
            let (name, code) = match failure.state {
                State::Blocked => ("BLOCKED", 3),
                State::Rejected => ("REJECTED", 1),
                State::Error | State::Pass => ("ERROR", 2),
            };
            eprintln!("apk2: {}", failure.message);
            print_status(name, &note_json, decide, &[]);
            ExitCode::from(code)
        }
    }
}

fn parse_args(
    action: Option<&OsStr>,
    mut args: impl Iterator<Item = OsString>,
    usage: &str,
) -> Result<Request, Failure> {
    let invalid = || Failure::blocked(usage);
    let action = action.and_then(OsStr::to_str).ok_or_else(invalid)?;
    let extra: &[&str] = match action {
        "check" | "view" => &["--accepted-at"],
        "decide" => &["--decision", "--reason", "--by", "--evidence", "--next"],
        _ => return Err(invalid()),
    };
    let mut options = BTreeMap::new();
    while let Some(option) = args.next() {
        let option = option.into_string().map_err(|_| invalid())?;
        let allowed = matches!(option.as_str(), "--root" | "--identity" | "--note")
            || extra.contains(&option.as_str());
        if !allowed
            || options
                .insert(option, args.next().ok_or_else(invalid)?)
                .is_some()
        {
            return Err(invalid());
        }
    }
    let root = options.remove("--root").map(PathBuf::from);
    let note = options.remove("--note").map(PathBuf::from);
    let mut text = |option: &str| {
        options
            .remove(option)
            .map(OsString::into_string)
            .transpose()
            .map_err(|_| invalid())
    };
    let identity = text("--identity")?;
    let mode = if action == "decide" {
        Mode::Decide {
            cells: [
                text("--decision")?.ok_or_else(invalid)?,
                text("--reason")?.ok_or_else(invalid)?,
                text("--by")?.ok_or_else(invalid)?,
                text("--evidence")?.ok_or_else(invalid)?,
            ],
            next: text("--next")?,
        }
    } else {
        let accepted = text("--accepted-at")?;
        if action == "check" {
            Mode::Check(accepted)
        } else {
            Mode::View(accepted)
        }
    };
    Ok(Request {
        mode,
        root,
        identity,
        note,
    })
}

fn locate(request: &Request) -> Result<(PathBuf, PathBuf, Option<String>), Failure> {
    let explicit = request
        .root
        .as_ref()
        .map(|path| path.canonicalize())
        .transpose()
        .map_err(|error| Failure::blocked(format!("invalid expected workspace root: {error}")))?;
    let directory = match &explicit {
        Some(root) => root.clone(),
        None => std::env::current_dir()?,
    };
    let root = Git::new(&directory).root().map_err(|error| {
        Failure::blocked(format!("cannot discover a Git working tree: {error}"))
    })?;
    if explicit.is_some_and(|expected| expected != root) {
        return Err(Failure::blocked(
            "discovered Git root differs from expected workspace",
        ));
    }
    let git = Git::new(&root);
    let origin = git
        .origin()
        .map_err(|error| Failure::blocked(format!("cannot resolve origin: {error}")))?;
    let mismatch = || Failure::blocked("unsupported origin or GitHub repository identity mismatch");
    let identity = github_identity(&origin).ok_or_else(mismatch)?;
    if request
        .identity
        .as_ref()
        .is_some_and(|expected| *expected != identity)
    {
        return Err(mismatch());
    }
    let loaded = policy::head(&git, &identity)?.map(|value| value.policy);
    let note = request
        .note
        .clone()
        .or_else(|| loaded.as_ref()?.note.as_ref().map(PathBuf::from))
        .ok_or_else(|| {
            Failure::blocked("pass --note or configure note in .apk2/policy.toml at HEAD")
        })?;
    Ok((root, note, loaded.and_then(|policy| policy.accepted_ref)))
}

fn execute(
    mode: &Mode,
    root: &Path,
    path: &Path,
    accepted: Option<&str>,
) -> Result<TaskOutput, TaskError> {
    let (source, metadata) = read_note(root, path)?;
    let note = validate(&source)?;
    let git = Git::new(root);
    match mode {
        Mode::Check(revision) => {
            accepted_commit(
                &git,
                revision.as_deref().or(accepted).unwrap_or(DEFAULT_ACCEPTED),
            )?;
            Ok(TaskOutput::Checked)
        }
        Mode::View(revision) => {
            let commit = accepted_commit(
                &git,
                revision.as_deref().or(accepted).unwrap_or(DEFAULT_ACCEPTED),
            )?;
            let relative: PathBuf = path.components().collect();
            let accepted = git.note_at(&commit, &relative)?.unwrap_or_default();
            let view = render_note(&note, path, &accepted);
            let size = view.chars().count();
            if size > VIEW_LIMIT {
                return Err(Failure::blocked(format!(
                    "task view exceeds the {VIEW_LIMIT} character budget by {} characters",
                    size - VIEW_LIMIT
                ))
                .into());
            }
            Ok(TaskOutput::View(view))
        }
        Mode::Decide { cells, next } => {
            let updated = update_note(&source, &note, cells, next.as_deref())?;
            let checked = validate(&updated)?;
            let line = checked
                .decisions
                .last()
                .expect("validated decision table")
                .line
                .number;
            replace_note(root, path, &source, &updated, &metadata)?;
            validate(&read_note(root, path)?.0)?;
            Ok(TaskOutput::Decision(line))
        }
    }
}

pub fn changed_note(
    root: &Path,
    git: &Git<'_>,
    base: &str,
    policy: &policy::Policy,
) -> Result<Option<(PathBuf, String)>, Failure> {
    let Some(note) = &policy.note else {
        return Ok(None);
    };
    let path: PathBuf = Path::new(note).components().collect();
    let (source, _) = read_note(root, &path)
        .map_err(|error| Failure::blocked(format!("task note {note}: {}", error.message)))?;
    if git.note_at(base, &path)?.as_deref() == Some(&source) {
        return Ok(None);
    }
    if let Err(TaskError::Invalid(violations)) = validate(&source) {
        let violation = &violations[0];
        return Err(Failure::blocked(format!(
            "{note}:{}: {}: {}",
            violation.line, violation.field, violation.problem
        )));
    }
    accepted_commit(
        git,
        policy.accepted_ref.as_deref().unwrap_or(DEFAULT_ACCEPTED),
    )?;
    Ok(Some((path, source)))
}

fn accepted_commit(git: &Git<'_>, revision: &str) -> Result<String, Failure> {
    git.resolve_accepted_commit(revision).map_err(|error| {
        Failure::blocked(format!(
            "cannot resolve accepted ref {}: {error}",
            revision.escape_debug()
        ))
    })
}
