use super::{
    Decision, Item, Line, Note, Section, TaskError, Violation, COLUMNS, DECISIONS, GOAL, NEXT,
    NO_DECISION, SCOPE, SECTIONS,
};

pub(super) fn validate(source: &str) -> Result<Note<'_>, TaskError> {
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

pub(super) fn sections<'a>(source: &'a str, violations: &mut Vec<Violation>) -> [Section<'a>; 4] {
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

pub(super) fn decision_rows<'a>(
    section: &Section<'a>,
    violations: &mut Vec<Violation>,
) -> Vec<Decision<'a>> {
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
