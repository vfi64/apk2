use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use crate::policy;
use crate::repository::{github_identity, is_object_id, Git};
use crate::scratch::Scratch;

pub struct Request {
    pub root: PathBuf,
    pub identity: String,
    pub base: String,
    pub paths: Vec<PathBuf>,
    pub checker: Option<PathBuf>,
    pub checks: Vec<String>,
    pub protected_change: bool,
    pub checker_args: Vec<OsString>,
}

pub struct Workspace {
    pub root: PathBuf,
    pub base: String,
    pub policy: Option<policy::Loaded>,
}

pub enum State {
    Pass,
    Rejected,
    Error,
    Blocked,
}

pub struct Report {
    pub state: State,
    pub base: Option<String>,
    pub tree: Option<String>,
    pub policy: Option<String>,
    pub checks: Vec<CheckResult>,
    pub protected_change: bool,
}

#[derive(serde::Serialize)]
pub struct CheckResult {
    name: String,
    exit: Option<i32>,
}

pub struct Failure {
    pub state: State,
    pub message: String,
}

impl Failure {
    pub fn blocked(message: impl Into<String>) -> Self {
        Self {
            state: State::Blocked,
            message: message.into(),
        }
    }
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self {
            state: State::Error,
            message: error.to_string(),
        }
    }
}

pub fn run(request: Request) -> Result<Report, Failure> {
    check(&resolve(&request)?, &request)
}

impl Workspace {
    pub fn git(&self) -> Git<'_> {
        Git::new(&self.root)
    }
}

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

pub fn resolve(request: &Request) -> Result<Workspace, Failure> {
    let root = resolve_root(&request.root, &request.identity)?;
    let git = Git::new(&root);
    if !is_object_id(&request.base) {
        return Err(Failure::blocked("base must be a full Git commit object ID"));
    }
    let base = git
        .commit(&request.base)
        .map_err(|error| Failure::blocked(format!("invalid base commit: {error}")))?;
    if !base.eq_ignore_ascii_case(&request.base) {
        return Err(Failure::blocked("base object must be a commit"));
    }
    if request
        .paths
        .iter()
        .any(|path| !is_relative_repo_path(path))
    {
        return Err(Failure::blocked(
            "selected paths must be relative to the workspace root",
        ));
    }

    let policy = policy::load(&git, &base, &request.identity)?;
    Ok(Workspace { root, base, policy })
}

pub fn check(workspace: &Workspace, request: &Request) -> Result<Report, Failure> {
    let git = workspace.git();
    let loaded = workspace.policy.as_ref();
    if request.checker.is_some() && loaded.is_some() {
        return Err(Failure::blocked(
            "policy present: omit `-- checker` to run the committed checks",
        ));
    }
    if request.checker.is_none() {
        let required = loaded.ok_or_else(policy::missing)?;
        if required.checks.is_empty() {
            return Err(Failure::blocked(
                ".apk2/policy.toml:1: checks: no checks configured",
            ));
        }
        for name in &request.checks {
            if !required.checks.iter().any(|(check, _)| check == name) {
                return Err(Failure::blocked(format!("unknown check: {name}")));
            }
        }
    }
    let protected = loaded
        .as_ref()
        .map_or(&[][..], |value| value.policy.protected.as_slice());
    let is_protected = |path: &Path| protected.iter().any(|prefix| path.starts_with(prefix));
    let blocked = || Failure::blocked("geschützter Pfad: eigener PR mit Owner-Freigabe");
    if request.protected_change {
        if !request.paths.iter().all(|path| is_protected(path)) {
            return Err(blocked());
        }
    } else if request.paths.iter().any(|path| is_protected(path)) {
        return Err(blocked());
    }
    let scratch = Scratch::new(&workspace.root)?;
    let before = git.checkout_snapshot(scratch.path())?;
    let index = scratch.path().join("index");
    let tree = git.candidate(&workspace.base, &request.paths, &index)?;
    // A selected ancestor can include a protected descendant even with a literal pathspec.
    if !protected.is_empty()
        && git
            .changed_paths(&workspace.base, &tree)?
            .iter()
            .any(|path| is_protected(path) != request.protected_change)
    {
        return Err(blocked());
    }
    let checkout = scratch.path().join("candidate");
    let environment = scratch.path().join("environment");
    std::fs::create_dir(&checkout)?;
    std::fs::create_dir(&environment)?;
    git.materialize(&tree, &checkout)?;

    let mut results = Vec::new();
    let state = if let Some(checker) = &request.checker {
        run_checker(
            checker.as_os_str(),
            &request.checker_args,
            &checkout,
            &environment,
        )
        .0
    } else {
        let mut state = State::Pass;
        let policy = loaded.expect("policy mode validated above");
        for (name, argv) in &policy.checks {
            if request.checks.is_empty() || request.checks.contains(name) {
                let (outcome, exit) =
                    run_checker(OsStr::new(&argv[0]), &argv[1..], &checkout, &environment);
                results.push(CheckResult {
                    name: name.clone(),
                    exit,
                });
                state = outcome;
                if !matches!(state, State::Pass) {
                    break;
                }
            }
        }
        state
    };

    let after = git.checkout_snapshot(scratch.path());
    let mut report = Report {
        state: State::Error,
        base: Some(workspace.base.clone()),
        tree: Some(tree),
        policy: loaded
            .filter(|_| request.checker.is_none())
            .map(|value| value.blob.clone()),
        protected_change: request.protected_change,
        checks: results,
    };
    let after = match after {
        Ok(after) => after,
        Err(error) => {
            eprintln!("apk2: could not read source checkout after the check: {error}");
            return Ok(report);
        }
    };
    let changes = before.changes(&after);
    if !changes.is_empty() {
        let mut paths: Vec<_> = changes.iter().take(20).map(ToString::to_string).collect();
        if changes.len() > 20 {
            paths.push(format!("… and {} more", changes.len() - 20));
        }
        eprintln!(
            "apk2: source checkout changed during the check: {}",
            paths.join(", ")
        );
        return Ok(report);
    }

    report.state = state;
    Ok(report)
}

fn run_checker(
    program: &OsStr,
    args: &[impl AsRef<OsStr>],
    checkout: &Path,
    environment: &Path,
) -> (State, Option<i32>) {
    let status = Command::new(program)
        .args(args)
        .current_dir(checkout)
        .env_clear()
        .env(
            "PATH",
            std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into()),
        )
        .env("HOME", environment)
        .env("TMPDIR", environment)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .status();
    match status {
        Ok(status) => {
            let code = status.code();
            let state = match code {
                Some(0) => State::Pass,
                Some(1) => State::Rejected,
                _ => {
                    eprintln!("apk2: checker terminated with {status}");
                    State::Error
                }
            };
            (state, code)
        }
        Err(error) => {
            eprintln!("apk2: could not start checker: {error}");
            (State::Error, None)
        }
    }
}
