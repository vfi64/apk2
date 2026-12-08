use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use super::parse::{decision_rows, sections};
use super::{Note, TaskError, Violation, DECISIONS, GOAL, NEXT, NO_DECISION};
use crate::gate::{is_relative_repo_path, Failure};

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

pub(super) fn read_note(root: &Path, note: &Path) -> Result<(String, Metadata), Failure> {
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

pub(super) fn replace_note(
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

pub(super) fn print_status(name: &str, note_json: &str, decide: bool, violations: &[Violation]) {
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

pub(super) fn json_string(value: &str) -> String {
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

pub(super) fn render_note(note: &Note<'_>, path: &Path, accepted: &str) -> String {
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

pub(super) fn update_note(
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
