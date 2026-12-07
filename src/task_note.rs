use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::gate::{is_relative_repo_path, Failure, State};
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

fn checked_file(root: &Path, note: &Path) -> Result<(PathBuf, Metadata), Failure> {
    if !is_relative_repo_path(note) {
        return Err(Failure::blocked(
            "note must be a non-empty path relative to the workspace root",
        ));
    }
    let path = root.join(note);
    let parent = path
        .parent()
        .expect("note is a relative file path")
        .canonicalize()?;
    if !parent.starts_with(root) {
        return Err(Failure::blocked(
            "note directory resolves outside the workspace root",
        ));
    }
    let path = parent.join(path.file_name().expect("normal final path component"));
    let metadata = fs::symlink_metadata(&path)?;
    if !metadata.is_file() {
        return Err(Failure::blocked(
            "note must be a regular file, not a symlink",
        ));
    }
    Ok((path, metadata))
}

fn read_note(root: &Path, note: &Path) -> Result<(String, Metadata), Failure> {
    let (path, metadata) = checked_file(root, note)?;
    let mut file = File::open(path)?;
    let opened = file.metadata()?;
    if !opened.is_file() || opened.dev() != metadata.dev() || opened.ino() != metadata.ino() {
        return Err(Failure::blocked("task note changed before reading"));
    }
    let mut source = String::new();
    file.read_to_string(&mut source)?;
    Ok((source, opened))
}

fn replace_note(
    root: &Path,
    note: &Path,
    source: &str,
    updated: &str,
    metadata: &Metadata,
) -> Result<(), Failure> {
    let (path, _) = checked_file(root, note)?;
    let parent = path.parent().expect("note has a verified directory");
    for attempt in 0..100 {
        let temp = parent.join(format!(".apk2-note-{}-{attempt}", std::process::id()));
        let mut file = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)
        {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        };
        let result = (|| {
            file.write_all(updated.as_bytes())?;
            file.set_permissions(metadata.permissions())?;
            file.sync_all()?;
            let (latest, current) = read_note(root, note)?;
            let (destination, _) = checked_file(root, note)?;
            if destination != path
                || latest != source
                || current.dev() != metadata.dev()
                || current.ino() != metadata.ino()
                || current.mode() != metadata.mode()
            {
                return Err(Failure::blocked("task note changed before replacement"));
            }
            fs::rename(&temp, destination)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        return result;
    }
    Err(io::Error::other("could not create a temporary task note").into())
}

fn print_status(name: &str, note_json: &str, decide: bool, violations: &[Violation]) {
    if decide {
        println!("{{\"state\":\"{name}\",\"note\":{note_json},\"decision_line\":null}}");
    } else {
        let entries = violations
            .iter()
            .map(|violation| {
                format!(
                    "{{\"line\":{},\"field\":{},\"problem\":{}}}",
                    violation.line,
                    json_string(violation.field),
                    json_string(violation.problem)
                )
            })
            .collect::<Vec<_>>();
        println!(
            "{{\"state\":\"{name}\",\"note\":{note_json},\"violations\":[{}]}}",
            entries.join(",")
        );
    }
}

fn json_string(value: &str) -> String {
    let mut json = String::from("\"");
    for character in value.chars() {
        match character {
            '"' => json.push_str("\\\""),
            '\\' => json.push_str("\\\\"),
            '\u{0}'..='\u{1f}' => {
                write!(json, "\\u{:04x}", u32::from(character)).expect("writing to String")
            }
            _ => json.push(character),
        }
    }
    json.push('"');
    json
}

fn validate(source: &str) -> Result<Note<'_>, TaskError> {
    let mut violations = Vec::new();
    let [goal, decisions, scope, next] = sections(source, &mut violations);
    let goals = list_items(&goal.lines, GOAL, &mut violations);
    if goal.heading > 0 && goals.is_empty() {
        violations.push(Violation::new(goal.heading, GOAL, "needs a criterion"));
    }
    let rows = decision_rows(&decisions, &mut violations);
    let (allowed, forbidden) = approval_lists(&scope, &mut violations);
    let steps = list_items(&next.lines, NEXT, &mut violations);
    if next.heading > 0 && steps.is_empty() {
        violations.push(Violation::new(next.heading, NEXT, "needs one list item"));
    }
    for extra in steps.iter().skip(1) {
        violations.push(Violation::new(
            extra.line.number,
            NEXT,
            "only one list item is allowed",
        ));
    }
    if !violations.is_empty() {
        violations.sort_by_key(|violation| violation.line);
        return Err(TaskError::Invalid(violations));
    }
    Ok(Note {
        goals,
        decisions: rows,
        allowed,
        forbidden,
        next: steps[0],
    })
}

fn sections<'a>(source: &'a str, violations: &mut Vec<Violation>) -> [Section<'a>; 4] {
    let mut sections = std::array::from_fn(|_| Section {
        heading: 0,
        lines: Vec::new(),
    });
    let mut active = None;
    let mut highest = None;
    let mut fence: Option<(u8, usize)> = None;
    let mut start = 0;
    let mut eof = 1;
    for (index, raw) in source.split_inclusive('\n').enumerate() {
        let text = raw
            .strip_suffix("\r\n")
            .or_else(|| raw.strip_suffix('\n'))
            .unwrap_or(raw);
        let line = Line {
            number: index + 1,
            start,
            text,
            ending: &raw[text.len()..],
        };
        start += raw.len();
        eof = line.number + 1;
        let trimmed = text.trim_start().as_bytes();
        if let Some(marker @ (b'`' | b'~')) = trimmed.first().copied() {
            let count = trimmed.iter().take_while(|&&byte| byte == marker).count();
            if count >= 3 && fence.is_none() {
                fence = Some((marker, count));
                continue;
            }
            if fence.is_some_and(|(previous, length)| marker == previous && count >= length)
                && trimmed[count..].iter().all(u8::is_ascii_whitespace)
            {
                fence = None;
                continue;
            }
        }
        if fence.is_some() {
            continue;
        }
        if let Some(heading) = text.trim_end().strip_prefix("## ") {
            active = SECTIONS.iter().position(|name| *name == heading);
            if let Some(i) = active {
                if sections[i].heading > 0 {
                    violations.push(Violation::new(
                        line.number,
                        SECTIONS[i],
                        "duplicate heading",
                    ));
                    active = None;
                } else {
                    sections[i].heading = line.number;
                    if highest.is_some_and(|last| i < last) {
                        violations.push(Violation::new(
                            line.number,
                            SECTIONS[i],
                            "heading out of order",
                        ));
                    }
                    highest = Some(highest.map_or(i, |last: usize| last.max(i)));
                }
            }
        } else if let Some(i) = active {
            sections[i].lines.push(line);
        }
    }
    for (section, field) in sections.iter().zip(SECTIONS) {
        if section.heading == 0 {
            violations.push(Violation::new(eof, field, "missing heading"));
        }
    }
    sections
}

fn list_item(line: Line<'_>) -> Option<Item<'_>> {
    let trimmed = line.text.trim_start();
    let end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
    let marker = &trimmed[..end];
    let ordered = marker.strip_suffix(['.', ')']).is_some_and(|digits| {
        !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
    });
    if !ordered && !matches!(marker, "-" | "+" | "*") {
        return None;
    }
    let rest = trimmed[end..].trim_start();
    Some(Item {
        line,
        start: line.end() - rest.len(),
        text: rest.trim_end(),
    })
}

fn list_items<'a>(
    lines: &[Line<'a>],
    field: &'static str,
    violations: &mut Vec<Violation>,
) -> Vec<Item<'a>> {
    lines
        .iter()
        .copied()
        .filter_map(list_item)
        .filter(|item| {
            if item.text.is_empty() {
                violations.push(Violation::new(item.line.number, field, "empty list item"));
                false
            } else {
                true
            }
        })
        .collect()
}

fn approval_lists<'a>(
    section: &Section<'a>,
    violations: &mut Vec<Violation>,
) -> (Vec<Item<'a>>, Vec<Item<'a>>) {
    let mut allowed = Vec::new();
    let mut forbidden = Vec::new();
    let mut labels = [None; 2];
    let mut active = None;
    for &line in &section.lines {
        if let Some(index) = match line.text.trim() {
            "Allowed:" => Some(0),
            "Not allowed:" => Some(1),
            _ => None,
        } {
            if labels[index].replace(line.number).is_some() {
                violations.push(Violation::new(
                    line.number,
                    SCOPE,
                    "duplicate approval label",
                ));
            }
            active = Some(index);
        } else if let (Some(index), Some(item)) = (active, list_item(line)) {
            if item.text.is_empty() {
                violations.push(Violation::new(
                    line.number,
                    SCOPE,
                    "empty approval list item",
                ));
            } else if index == 0 {
                allowed.push(item);
            } else {
                forbidden.push(item);
            }
        }
    }
    if section.heading > 0 {
        if allowed.is_empty() {
            violations.push(Violation::new(
                labels[0].unwrap_or(section.heading),
                SCOPE,
                "Allowed: needs a list item",
            ));
        }
        if forbidden.is_empty() {
            violations.push(Violation::new(
                labels[1].unwrap_or(section.heading),
                SCOPE,
                "Not allowed: needs a list item",
            ));
        }
    }
    (allowed, forbidden)
}

fn table_cells(line: &str) -> Option<[&str; 4]> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = line.strip_suffix('|').unwrap_or(line);
    let mut parts = line.split('|').map(str::trim);
    let cells = [parts.next()?, parts.next()?, parts.next()?, parts.next()?];
    parts.next().is_none().then_some(cells)
}

fn separator(line: &str) -> bool {
    table_cells(line).is_some_and(|cells| {
        cells.iter().all(|cell| {
            let dashes = cell.trim_matches(':');
            dashes.len() >= 3 && dashes.bytes().all(|byte| byte == b'-')
        })
    })
}

fn decision_rows<'a>(section: &Section<'a>, violations: &mut Vec<Violation>) -> Vec<Decision<'a>> {
    if section.heading == 0 {
        return Vec::new();
    }
    let Some(header) = section
        .lines
        .iter()
        .position(|line| table_cells(line.text) == Some(COLUMNS))
    else {
        let line = section
            .lines
            .iter()
            .find(|line| line.text.contains('|'))
            .map_or(section.heading, |line| line.number);
        violations.push(Violation::new(
            line,
            DECISIONS,
            "missing Decision | Reason | Decided by | Evidence table",
        ));
        return Vec::new();
    };
    let Some(divider) = section.lines.get(header + 1) else {
        violations.push(Violation::new(
            section.lines[header].number,
            DECISIONS,
            "missing table separator",
        ));
        return Vec::new();
    };
    if !separator(divider.text) {
        violations.push(Violation::new(
            divider.number,
            DECISIONS,
            "invalid table separator",
        ));
        return Vec::new();
    }
    let mut rows = Vec::new();
    for &line in section.lines[header + 2..]
        .iter()
        .take_while(|line| line.text.contains('|'))
    {
        match table_cells(line.text) {
            Some(cells) if cells != COLUMNS && cells.iter().all(|cell| !cell.is_empty()) => {
                rows.push(Decision { line, cells })
            }
            _ => violations.push(Violation::new(
                line.number,
                DECISIONS,
                "needs four non-empty decision cells",
            )),
        }
    }
    if rows.is_empty() {
        violations.push(Violation::new(
            section.lines[header].number,
            DECISIONS,
            "needs at least one decision row",
        ));
    }
    for row in &rows {
        if rows.len() > 1 && row.cells == NO_DECISION {
            violations.push(Violation::new(
                row.line.number,
                DECISIONS,
                "none so far must be the only row",
            ));
        }
    }
    for line in &section.lines[header + 1..] {
        if table_cells(line.text) == Some(COLUMNS) {
            violations.push(Violation::new(
                line.number,
                DECISIONS,
                "duplicate decision table",
            ));
        }
    }
    rows
}

fn render_note(note: &Note<'_>, path: &Path, accepted: &str) -> String {
    let mut ignored = Vec::new();
    let accepted_sections = sections(accepted, &mut ignored);
    let accepted_rows = decision_rows(&accepted_sections[1], &mut ignored);
    let accepted: BTreeSet<_> = accepted_rows.iter().map(|row| row.cells).collect();
    let source = path.to_string_lossy();
    let mut view = String::new();
    let mut append = |line: usize, heading: &str, text: &str| {
        writeln!(view, "{}:{line} {heading} — {text}", source.escape_debug())
            .expect("writing to String");
    };
    append(note.next.line.number, NEXT, note.next.text);
    for (label, items) in [("Allowed", &note.allowed), ("Not allowed", &note.forbidden)] {
        for item in items {
            append(item.line.number, label, item.text);
        }
    }
    if let Some(row) = note.decisions.iter().find(|row| row.cells == NO_DECISION) {
        append(row.line.number, DECISIONS, "none so far");
    }
    for (status, wanted) in [("accepted", true), ("proposed", false)] {
        for row in &note.decisions {
            if row.cells != NO_DECISION && accepted.contains(&row.cells) == wanted {
                append(row.line.number, status, &row.cells.join(" | "));
            }
        }
    }
    for goal in &note.goals {
        append(goal.line.number, GOAL, goal.text);
    }
    view
}

fn update_note(
    source: &str,
    note: &Note<'_>,
    cells: &[String; 4],
    next: Option<&str>,
) -> Result<String, TaskError> {
    let row = note.decisions.last().expect("validated decision table");
    let mut violations = Vec::new();
    for value in cells {
        if value.trim().is_empty() || value.contains(['|', '\r', '\n']) {
            violations.push(Violation::new(
                row.line.number,
                DECISIONS,
                "each argument must be non-empty and contain no pipes or line breaks",
            ));
            break;
        }
    }
    if next.is_some_and(|value| value.trim().is_empty() || value.contains(['|', '\r', '\n'])) {
        violations.push(Violation::new(
            note.next.line.number,
            NEXT,
            "argument must be non-empty and contain no pipes or line breaks",
        ));
    }
    if !violations.is_empty() {
        return Err(TaskError::Invalid(violations));
    }
    let mut updated = source.to_owned();
    // Edit the later span first so the decision-table offsets stay valid.
    if let Some(next) = next {
        updated.replace_range(note.next.start..note.next.line.end(), next.trim());
    }
    let new_row = format!(
        "| {} |",
        cells
            .iter()
            .map(|value| value.trim())
            .collect::<Vec<_>>()
            .join(" | ")
    );
    if row.cells == NO_DECISION {
        updated.replace_range(row.line.start..row.line.end(), &new_row);
    } else {
        updated.insert_str(row.line.end(), &format!("{}{new_row}", row.line.ending));
    }
    Ok(updated)
}
