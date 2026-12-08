use std::fs::Metadata;
use std::path::Path;

use super::files::{read_note, replace_note};
use super::parse::validate;
use super::{Note, TaskError, TaskOutput, Violation, DECISIONS, NEXT, NO_DECISION};
use crate::core::outcome::Failure;

pub(super) const OPTIONS: &[&str] = &[
    "--decision",
    "--reason",
    "--by",
    "--evidence",
    "--next",
    "--supersedes",
];

pub(super) enum Edit {
    Next(String),
    Decision {
        cells: [String; 4],
        next: Option<String>,
        supersedes: Option<usize>,
    },
}

impl Edit {
    pub(super) fn parse(
        mut text: impl FnMut(&str) -> Result<Option<String>, Failure>,
        invalid: impl Fn() -> Failure,
    ) -> Result<Self, Failure> {
        let decision = text("--decision")?;
        let reason = text("--reason")?;
        let by = text("--by")?;
        let evidence = text("--evidence")?;
        let next = text("--next")?;
        let supersedes = text("--supersedes")?;
        match (decision, reason, by, evidence) {
            (Some(decision), Some(reason), Some(by), Some(evidence)) => Ok(Self::Decision {
                cells: [decision, reason, by, evidence],
                next,
                supersedes: supersedes
                    .map(|line| line.parse().map_err(|_| invalid()))
                    .transpose()?,
            }),
            (None, None, None, None) if supersedes.is_none() => {
                Ok(Self::Next(next.ok_or_else(invalid)?))
            }
            _ => Err(invalid()),
        }
    }

    pub(super) fn apply(
        &self,
        root: &Path,
        path: &Path,
        source: &str,
        note: &Note<'_>,
        metadata: &Metadata,
    ) -> Result<TaskOutput, TaskError> {
        let (decision, next) = match self {
            Self::Next(next) => (None, Some(next.as_str())),
            Self::Decision {
                cells,
                next,
                supersedes,
            } => {
                let row = if let Some(line) = supersedes {
                    note.decisions
                        .iter()
                        .find(|row| row.line.number == *line && row.cells != NO_DECISION)
                        .ok_or_else(|| {
                            Failure::blocked(format!("line {line} is not a decision row"))
                        })?;
                    *line
                } else {
                    note.decisions
                        .last()
                        .expect("validated decision table")
                        .line
                        .number
                };
                (Some((cells, row, supersedes.is_some())), next.as_deref())
            }
        };
        let mut violations = Vec::new();
        if let Some((cells, line, _)) = decision {
            if cells.iter().any(|cell| invalid_cell(cell)) {
                violations.push(Violation::new(
                    line,
                    DECISIONS,
                    "each argument must be non-empty and contain no pipes or line breaks",
                ));
            }
        }
        if next.is_some_and(invalid_cell) {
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
        if let Some(next) = next {
            // Edit the later span first so the decision-table offsets stay valid.
            updated.replace_range(note.next.start..note.next.line.end(), next.trim());
        }
        let line = decision.map(|(cells, line, replacing)| {
            write_decision(&mut updated, note, cells, line, replacing)
        });
        validate(&updated)?;
        replace_note(root, path, source, &updated, metadata)?;
        validate(&read_note(root, path)?.0)?;
        Ok(TaskOutput::Decision(line))
    }
}

fn invalid_cell(value: &str) -> bool {
    value.trim().is_empty() || value.contains(['|', '\r', '\n'])
}

fn write_decision(
    updated: &mut String,
    note: &Note<'_>,
    cells: &[String; 4],
    line: usize,
    replacing: bool,
) -> usize {
    let row = note
        .decisions
        .iter()
        .find(|row| row.line.number == line)
        .expect("validated decision row");
    let cells = cells.each_ref().map(|value| value.trim());
    let new_row = format!("| {} |", cells.join(" | "));
    if replacing || row.cells == NO_DECISION {
        updated.replace_range(row.line.start..row.line.end(), &new_row);
        line
    } else {
        updated.insert_str(row.line.end(), &format!("{}{new_row}", row.line.ending));
        line + 1
    }
}
