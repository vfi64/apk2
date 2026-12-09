use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);
const IDENTITY: &str = "github.com/vfi64/apk2";
const NOTE: &str = "note.md";
const ACCEPTED: &str = "refs/heads/accepted";
const CONTENT: &str = "# Task\n\n## Goal and acceptance\n- Two checks pass\n\n## Decisions\n| Decision | Reason | Decided by | Evidence |\n| --- | --- | --- | --- |\n| none so far | none so far | none so far | none so far |\n\n## Scope of approval\nAllowed:\n- Local work\nNot allowed:\n- Publish\n\n## Next step\n- Owner decides F1–F9\n";
const DECISION: [&str; 8] = [
    "--decision",
    "F1 fail closed",
    "--reason",
    "Owner selected it",
    "--by",
    "vfi64",
    "--evidence",
    "Session 1",
];

struct Repo(PathBuf);

impl Repo {
    fn new() -> Self {
        Self::new_in(&std::env::temp_dir())
    }

    fn with_owner_policy() -> Self {
        let repo = Self::new();
        fs::create_dir(repo.0.join(".apk2")).unwrap();
        fs::write(repo.0.join(".apk2/policy.toml"),
            "schema = 1\nidentity = 'github.com/vfi64/apk2'\nprotected = []\n[hook]\ndeny = []\nallow = []\n").unwrap();
        repo.git(&["add", "--", ".apk2/policy.toml"]);
        repo.git(&["commit", "-qm", "Configure owner identity"]);
        repo
    }

    fn new_in(parent: &Path) -> Self {
        let number = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let root = parent.join(format!("apk2-note-tests-{}-{number}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let repo = Repo(root.canonicalize().unwrap());
        repo.git(&["init", "-q", "-b", "accepted"]);
        repo.git(&[
            "remote",
            "add",
            "origin",
            "https://github.com/vfi64/apk2.git",
        ]);
        repo.write(CONTENT);
        repo.git(&["add", "--", NOTE]);
        repo.git(&["commit", "-qm", "Baseline"]);
        repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        repo.git(&[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ]);
        repo
    }

    fn write(&self, contents: &str) {
        fs::write(self.0.join(NOTE), contents).unwrap();
    }

    fn git(&self, args: &[&str]) -> Vec<u8> {
        let output = Command::new("git")
            .current_dir(&self.0)
            .args([
                "-c",
                "user.name=apk2 fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        output.stdout
    }

    fn run(&self, action: &str, note: &Path, args: &[&str]) -> Output {
        self.run_at(action, &self.0, IDENTITY, note, args)
    }

    fn run_at(
        &self,
        action: &str,
        root: &Path,
        identity: &str,
        note: &Path,
        args: &[&str],
    ) -> Output {
        Command::new(env!("CARGO_BIN_EXE_apk2"))
            .current_dir(&self.0)
            .args(["task", action, "--root"])
            .arg(root)
            .args(["--identity", identity, "--note"])
            .arg(note)
            .args(args)
            .output()
            .unwrap()
    }

    fn task(&self, action: &str, args: &[&str]) -> Output {
        self.run(action, Path::new(NOTE), args)
    }

    fn git_state(&self) -> [Vec<u8>; 3] {
        [
            self.git(&["--no-optional-locks", "status", "--porcelain=v1", "-z"]),
            self.git(&["ls-files", "--stage", "-z"]),
            self.git(&[
                "for-each-ref",
                "--format=%(refname) %(objectname) %(symref)",
            ]),
        ]
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn expect_code(output: &Output, code: i32) {
    assert_eq!(
        output.status.code(),
        Some(code),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn state(output: &Output, code: i32, name: &str) -> String {
    expect_code(output, code);
    let stdout = String::from_utf8(output.stdout.clone()).unwrap();
    assert!(
        stdout.contains(&format!("\"state\":\"{name}\"")),
        "{stdout}"
    );
    stdout
}

#[test]
fn checks_valid_notes_and_renders_a_deterministic_sourced_view() {
    let repo = Repo::new();
    let check = repo.task("check", &[]);
    assert_eq!(
        state(&check, 0, "PASS"),
        "{\"state\":\"PASS\",\"note\":\"note.md\",\"violations\":[]}\n"
    );
    let first = repo.task("view", &[]);
    expect_code(&first, 0);
    assert_eq!(repo.task("view", &[]).stdout, first.stdout);
    let view = String::from_utf8(first.stdout).unwrap();
    let (proposal_state, note) = view.split_once("\n\n").unwrap();
    assert!(proposal_state.starts_with("apk2 state"));
    let lines: Vec<_> = note.lines().collect();
    assert_eq!(lines.len(), 5);
    assert_eq!(lines[3], "note.md:9 Decisions — none so far");
    assert!(!view.contains("accepted") && !view.contains("proposed"));
    for (line, source) in lines.iter().zip([18, 13, 15, 9, 4]) {
        assert!(line.starts_with(&format!("note.md:{source} ")), "{line}");
    }
    let extra = CONTENT.replace(
        "## Decisions",
        "## Background\nIgnored text\n\n## Decisions",
    );
    repo.write(&extra);
    state(&repo.task("check", &[]), 0, "PASS");
}

#[test]
fn rejects_missing_empty_duplicate_and_out_of_order_fields() {
    let repo = Repo::new();
    for (field, body, line, next) in [
        ("Goal and acceptance", "- Two checks pass\n", 3, 5),
        ("Decisions", "| Decision | Reason | Decided by | Evidence |\n| --- | --- | --- | --- |\n| none so far | none so far | none so far | none so far |\n", 6, 8),
        ("Scope of approval", "Allowed:\n- Local work\nNot allowed:\n- Publish\n", 11, 13),
        ("Next step", "- Owner decides F1–F9\n", 17, 19),
    ] {
        let heading = format!("## {field}\n");
        let section = format!("{heading}{body}");
        for (contents, expected_line) in [
            (CONTENT.replace(&section, ""), CONTENT.replace(&section, "").lines().count() + 1),
            (CONTENT.replace(&section, &heading), line),
            (CONTENT.replace(&section, &format!("{heading}{body}## {field}\n")), next + body.lines().count() - 1),
        ] {
            repo.write(&contents);
            let output = repo.task("check", &[]);
            let json = state(&output, 1, "REJECTED");
            assert!(json.contains(&format!("\"line\":{expected_line},\"field\":\"{field}\"")), "{json}");
            assert!(String::from_utf8_lossy(&output.stderr).contains(&format!("note.md:{expected_line}")));
        }
    }
    for (contents, line, field) in [
        (
            CONTENT.replace(
                "| none so far | none so far | none so far | none so far |",
                "| Ship | | Owner | run 1 |",
            ),
            9,
            "Decisions",
        ),
        (
            CONTENT.replace("- Local work\n", ""),
            12,
            "Scope of approval",
        ),
        (CONTENT.replace("- Publish\n", ""), 14, "Scope of approval"),
    ] {
        repo.write(&contents);
        let check = repo.task("check", &[]);
        assert!(state(&check, 1, "REJECTED")
            .contains(&format!("\"line\":{line},\"field\":\"{field}\"")));
        let view = repo.task("view", &[]);
        expect_code(&view, 1);
        assert_eq!(view.stdout, check.stdout);
        assert_eq!(view.stderr, check.stderr);
    }
    repo.write(&format!("{CONTENT}- Another next step\n"));
    assert!(state(&repo.task("check", &[]), 1, "REJECTED")
        .contains("\"line\":19,\"field\":\"Next step\""));
    repo.write(
        &CONTENT
            .replace("## Goal and acceptance", "## Next step")
            .replace("## Next step\n- Owner", "## Goal and acceptance\n- Owner"),
    );
    assert!(state(&repo.task("check", &[]), 1, "REJECTED").contains("out of order"));
}

#[test]
fn distinguishes_proposed_and_accepted_rows_and_sorts_them() {
    let repo = Repo::new();
    let row = "| Ship | Stable | Owner | run 1 |";
    let mut contents = CONTENT.replace(
        "| none so far | none so far | none so far | none so far |",
        row,
    );
    repo.write(&contents);
    let view = repo.task("view", &["--accepted-at", ACCEPTED]);
    expect_code(&view, 0);
    assert!(String::from_utf8_lossy(&view.stdout).contains("proposed"));
    repo.git(&["add", "--", NOTE]);
    repo.git(&["commit", "-qm", "Accept decision"]);
    let view = repo.task("view", &["--accepted-at", ACCEPTED]);
    expect_code(&view, 0);
    assert!(String::from_utf8_lossy(&view.stdout).contains("accepted"));
    contents = contents.replace(row, &format!("| New | New reason | Owner | run 2 |\n{row}"));
    repo.write(&contents);
    let view = repo.task("view", &["--accepted-at", ACCEPTED]);
    expect_code(&view, 0);
    let view = String::from_utf8(view.stdout).unwrap();
    assert!(view.find("accepted").unwrap() < view.find("proposed").unwrap());
    repo.write(&contents.replace("Stable", "Changed"));
    let view = repo.task("view", &["--accepted-at", ACCEPTED]);
    expect_code(&view, 0);
    assert_eq!(
        String::from_utf8_lossy(&view.stdout)
            .matches("proposed")
            .count(),
        2
    );
}

#[test]
fn blocks_an_oversize_view_without_rendering_any_part() {
    let repo = Repo::new();
    let view = repo.task("view", &[]);
    expect_code(&view, 0);
    let extra = 16_000 - String::from_utf8(view.stdout).unwrap().chars().count() + 17;
    repo.write(&CONTENT.replace(
        "Two checks pass",
        &format!("Two checks pass{}", "ü".repeat(extra)),
    ));
    let output = repo.task("view", &[]);
    assert!(!state(&output, 3, "BLOCKED").contains("Local work"));
    assert!(String::from_utf8_lossy(&output.stderr).contains("17 characters"));
}

#[test]
fn blocks_missing_accepted_refs_and_treats_a_missing_historical_note_as_proposed() {
    let repo = Repo::new();
    for action in ["check", "view"] {
        state(
            &repo.task(action, &["--accepted-at", "refs/heads/missing"]),
            3,
            "BLOCKED",
        );
    }
    repo.git(&["symbolic-ref", "--delete", "refs/remotes/origin/HEAD"]);
    state(&repo.task("view", &[]), 3, "BLOCKED");
    repo.git(&["rm", "--cached", "--", NOTE]);
    repo.git(&["commit", "-qm", "Note absent from accepted ref"]);
    repo.write(&CONTENT.replace(
        "| none so far | none so far | none so far | none so far |",
        "| Proceed | Good | Owner | run 1 |",
    ));
    let view = repo.task("view", &["--accepted-at", ACCEPTED]);
    expect_code(&view, 0);
    assert!(String::from_utf8_lossy(&view.stdout).contains("proposed"));
}

#[test]
fn blocks_non_root_paths_and_mismatched_identity() {
    let repo = Repo::new();
    let subdir = repo.0.join("subdir");
    fs::create_dir(&subdir).unwrap();
    for action in ["check", "view", "decide"] {
        let args = if action == "decide" {
            &DECISION[..]
        } else {
            &[]
        };
        let output = repo.run_at(action, &subdir, IDENTITY, Path::new(NOTE), args);
        state(&output, 3, "BLOCKED");
        assert_eq!(
            output.stderr,
            b"apk2: discovered Git root differs from expected workspace\n"
        );
        let output = repo.run_at(
            action,
            &repo.0,
            "github.com/elsewhere/apk2",
            Path::new(NOTE),
            args,
        );
        state(&output, 3, "BLOCKED");
        assert_eq!(
            output.stderr,
            b"apk2: unsupported origin or GitHub repository identity mismatch\n"
        );
    }
}

#[test]
fn check_and_view_leave_the_checkout_index_and_refs_unchanged() {
    let repo = Repo::new();
    repo.git(&["config", "core.fileMode", "true"]);
    repo.write(&CONTENT.replace("Local work", "Staged work"));
    repo.git(&["add", "--", NOTE]);
    repo.write(&CONTENT.replace("Local work", "Working copy"));
    fs::write(repo.0.join("foreign"), b"untracked work").unwrap();
    let before = repo.git_state();
    let index = fs::read(repo.0.join(".git/index")).unwrap();
    let contents = fs::read(repo.0.join(NOTE)).unwrap();
    state(&repo.task("check", &[]), 0, "PASS");
    expect_code(&repo.task("view", &[]), 0);
    assert_eq!(repo.git_state(), before);
    assert_eq!(fs::read(repo.0.join(".git/index")).unwrap(), index);
    assert_eq!(fs::read(repo.0.join(NOTE)).unwrap(), contents);
    assert_eq!(fs::read(repo.0.join("foreign")).unwrap(), b"untracked work");
}

#[test]
fn decide_records_the_owner_decision_and_next_step_for_a_new_process() {
    let repo = Repo::with_owner_policy();
    let old = repo.task("view", &[]);
    expect_code(&old, 0);
    assert!(String::from_utf8_lossy(&old.stdout).contains("Owner decides F1–F9"));
    let note = repo.0.join(NOTE);
    fs::set_permissions(&note, fs::Permissions::from_mode(0o640)).unwrap();
    let mut args = DECISION.to_vec();
    args.extend(["--next", "pure move first"]);
    let output = repo.task("decide", &args);
    assert_eq!(
        state(&output, 0, "PASS"),
        "{\"state\":\"PASS\",\"note\":\"note.md\",\"decision_line\":9}\n"
    );
    assert_eq!(
        fs::metadata(&note).unwrap().permissions().mode() & 0o777,
        0o640
    );
    let view = repo.task("view", &[]);
    expect_code(&view, 0);
    let view = String::from_utf8(view.stdout).unwrap();
    assert!(
        view.contains("pure move first")
            && view.contains("proposed")
            && view.contains("F1 fail closed")
    );
    assert!(!view.contains("Owner decides F1–F9") && !view.contains("none so far"));
    let mut second = DECISION;
    second[1] = "F2 leave the gate in place";
    assert!(state(&repo.task("decide", &second), 0, "PASS").contains("\"decision_line\":10"));
    let view = repo.task("view", &[]);
    expect_code(&view, 0);
    let view = String::from_utf8(view.stdout).unwrap();
    assert!(
        view.contains("F1 fail closed")
            && view.contains("F2 leave the gate in place")
            && view.contains("pure move first")
    );
}

#[test]
fn decide_rejects_invalid_notes_or_values_and_never_updates_index_or_refs() {
    let repo = Repo::with_owner_policy();
    let invalid = CONTENT.replace("## Decisions", "## Unknown");
    repo.write(&invalid);
    let [_, index, refs] = repo.git_state();
    let index_bytes = fs::read(repo.0.join(".git/index")).unwrap();
    state(&repo.task("decide", &DECISION), 1, "REJECTED");
    assert_eq!(fs::read_to_string(repo.0.join(NOTE)).unwrap(), invalid);
    repo.write(CONTENT);
    for value in ["invalid | decision", "two\nlines", "two\rlines", " "] {
        let mut args = DECISION;
        args[1] = value;
        state(&repo.task("decide", &args), 1, "REJECTED");
        assert_eq!(fs::read_to_string(repo.0.join(NOTE)).unwrap(), CONTENT);
    }
    state(&repo.task("decide", &DECISION), 0, "PASS");
    let [_, later_index, later_refs] = repo.git_state();
    assert_eq!(later_index, index);
    assert_eq!(later_refs, refs);
    assert_eq!(fs::read(repo.0.join(".git/index")).unwrap(), index_bytes);
}

#[test]
fn blocks_path_traversal_absolute_paths_and_symlink_escapes_for_all_commands() {
    let foreign = Repo::new();
    let repo = Repo::new_in(&foreign.0);
    let outside = foreign.0.join(NOTE);
    symlink(&outside, repo.0.join("link.md")).unwrap();
    symlink(&foreign.0, repo.0.join("linked-dir")).unwrap();
    for note in [
        Path::new("../note.md"),
        outside.as_path(),
        Path::new("link.md"),
        Path::new("linked-dir/note.md"),
        Path::new(""),
        Path::new("."),
    ] {
        for action in ["check", "view", "decide"] {
            let args = if action == "decide" {
                &DECISION[..]
            } else {
                &[]
            };
            let output = repo.run(action, note, args);
            let json = state(&output, 3, "BLOCKED");
            assert!(
                json.contains(&format!("\"note\":\"{}\"", note.display())),
                "{json}"
            );
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.starts_with("apk2: note "), "{stderr}");
            assert_eq!(fs::read(&outside).unwrap(), CONTENT.as_bytes());
        }
    }
    assert_eq!(fs::read(repo.0.join(NOTE)).unwrap(), CONTENT.as_bytes());
}

#[test]
fn reports_missing_and_invalid_utf8_notes_as_errors() {
    let repo = Repo::new();
    state(&repo.run("check", Path::new("absent.md"), &[]), 2, "ERROR");
    fs::write(repo.0.join(NOTE), [0xff]).unwrap();
    for action in ["check", "view", "decide"] {
        let args = if action == "decide" {
            &DECISION[..]
        } else {
            &[]
        };
        state(&repo.task(action, args), 2, "ERROR");
        assert_eq!(fs::read(repo.0.join(NOTE)).unwrap(), [0xff]);
    }
}

#[test]
fn task_accepts_an_explicit_root_from_outside_a_repository() {
    let repo = Repo::new();
    let outside = repo.0.parent().unwrap();
    let discovery = Command::new("git")
        .current_dir(outside)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .unwrap();
    assert!(!discovery.status.success());
    fs::write(repo.0.join("TASK.md"), CONTENT).unwrap();
    for identity in [&["--identity", IDENTITY][..], &[]] {
        let output = Command::new(env!("CARGO_BIN_EXE_apk2"))
            .current_dir(outside)
            .args(["task", "view", "--root"])
            .arg(&repo.0)
            .args(identity)
            .args(["--note", "TASK.md"])
            .output()
            .unwrap();
        expect_code(&output, 0);
        assert!(String::from_utf8_lossy(&output.stdout).contains("TASK.md:18 Next step"));
    }
}

#[test]
fn s5b_decide_replaces_in_place_and_can_change_only_the_next_step() {
    let repo = Repo::with_owner_policy();
    let note = repo.0.join(NOTE);
    let initial = fs::read(&note).unwrap();
    let mut args = DECISION.to_vec();
    args.extend(["--supersedes", "9"]);
    state(&repo.task("decide", &args), 3, "BLOCKED");
    assert_eq!(fs::read(&note).unwrap(), initial);
    state(&repo.task("decide", &DECISION), 0, "PASS");
    let mut second = DECISION;
    second[1] = "Keep the earlier decision";
    state(&repo.task("decide", &second), 0, "PASS");
    let before = fs::read_to_string(&note).unwrap();

    let mut replacement = DECISION;
    replacement[1] = "Use the updated decision";
    let args = replacement
        .into_iter()
        .chain(["--supersedes", "9"])
        .collect::<Vec<_>>();
    assert!(state(&repo.task("decide", &args), 0, "PASS").contains("\"decision_line\":9"));
    let replaced = before.replace("F1 fail closed", "Use the updated decision");
    assert_eq!(fs::read_to_string(&note).unwrap(), replaced);
    let after_refs = repo.git_state();
    let result = repo.task("decide", &["--next", "Ask about the format"]);
    assert!(state(&result, 0, "PASS").contains("\"decision_line\":null"));
    let updated = replaced.replace("Owner decides F1–F9", "Ask about the format");
    assert_eq!(fs::read_to_string(&note).unwrap(), updated);
    assert_eq!(repo.git_state(), after_refs);

    for args in [
        vec!["--decision", "incomplete", "--next", "still incomplete"],
        vec!["--next", "only next", "--supersedes", "9"],
    ] {
        let output = repo.task("decide", &args);
        state(&output, 3, "BLOCKED");
        assert!(String::from_utf8_lossy(&output.stderr).contains("usage:"));
    }
    let invalid = replacement
        .into_iter()
        .chain(["--supersedes", "18"])
        .collect::<Vec<_>>();
    state(&repo.task("decide", &invalid), 3, "BLOCKED");
    assert_eq!(fs::read_to_string(&note).unwrap(), updated);
}

#[test]
fn s5b_view_without_proposals_follows_the_note() {
    let repo = Repo::new();
    let output = repo.task("view", &[]);
    expect_code(&output, 0);
    let view = String::from_utf8(output.stdout).unwrap();
    assert!(view.starts_with("apk2 state"));
    assert!(view.contains("remote state as of the last fetch or push"));
    assert!(view.contains("Next action: Follow the note's next step."));
    assert!(view.contains("Owner decides F1–F9"));
}

#[test]
fn s5b_view_limits_worktree_differences_to_five_paths() {
    let repo = Repo::new();
    for index in 1..=6 {
        let path = repo.0.join(format!("path-{index}"));
        fs::write(&path, "selected content").unwrap();
        repo.git(&["add", "--", path.to_str().unwrap()]);
    }
    let tree = repo.git(&["write-tree"]);
    let tree = std::str::from_utf8(&tree).unwrap().trim();
    let commit = repo.git(&["commit-tree", tree, "-p", "HEAD", "-m", "Proposal"]);
    let commit = std::str::from_utf8(&commit).unwrap().trim();
    repo.git(&["update-ref", "refs/apk2/proposals/limit", commit]);
    repo.git(&["read-tree", "HEAD"]);
    for index in 1..=6 {
        fs::remove_file(repo.0.join(format!("path-{index}"))).unwrap();
    }
    let output = repo.task("view", &[]);
    expect_code(&output, 0);
    let view = String::from_utf8(output.stdout).unwrap();
    assert!(view.contains("worktree differs (path-1, path-2, path-3, path-4, path-5, …)"));
    assert!(!view.contains("path-6"));
}
