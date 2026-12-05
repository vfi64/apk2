use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);

struct Repo {
    root: PathBuf,
    base: String,
}

impl Repo {
    fn new() -> Self {
        let number = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("apk2-tests-{}-{number}", std::process::id()));
        fs::create_dir(&root).unwrap();
        git(&root, &["init", "-q", "-b", "source"]);
        git(&root, &["config", "user.name", "apk2 fixture"]);
        git(&root, &["config", "user.email", "fixture@example.invalid"]);
        git(
            &root,
            &[
                "remote",
                "add",
                "origin",
                "ssh://git@github.com:22/VFI64/Apk2.git",
            ],
        );
        fs::write(root.join("selected"), "baseline\n").unwrap();
        fs::write(root.join("unrelated"), "baseline\n").unwrap();
        fs::write(root.join(".gitattributes"), "selected text eol=crlf\n").unwrap();
        git(&root, &["add", "--", "."]);
        git(&root, &["commit", "-qm", "Fixture baseline"]);
        let base = git(&root, &["rev-parse", "HEAD"]);
        Self {
            root: root.canonicalize().unwrap(),
            base,
        }
    }

    fn gate(&self, cwd: &Path, identity: &str, paths: &[&str], checker: &str) -> Output {
        self.gate_command(cwd, identity, paths, checker)
            .output()
            .unwrap()
    }

    fn gate_command(&self, cwd: &Path, identity: &str, paths: &[&str], checker: &str) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_apk2"));
        command.current_dir(cwd).args([
            "gate",
            "--root",
            self.root.to_str().unwrap(),
            "--identity",
            identity,
            "--base",
            &self.base,
        ]);
        for path in paths {
            command.args(["--path", path]);
        }
        command.args(["--", "/bin/sh", "-c", checker]);
        command
    }

    fn propose(&self, name: &str, message: &str, checker: &str) -> Output {
        self.propose_command(name, message, checker)
            .output()
            .unwrap()
    }

    fn propose_command(&self, name: &str, message: &str, checker: &str) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_apk2"));
        command.current_dir(&self.root).args([
            "propose",
            "--root",
            self.root.to_str().unwrap(),
            "--identity",
            "github.com/vfi64/apk2",
            "--base",
            &self.base,
            "--source-ref",
            "refs/heads/source",
            "--proposal",
            name,
            "--message",
            message,
            "--path",
            "selected",
            "--",
            "/bin/sh",
            "-c",
            checker,
            "checker",
            self.root.to_str().unwrap(),
        ]);
        command
    }

    fn proposal_refs(&self) -> String {
        git(
            &self.root,
            &[
                "for-each-ref",
                "--format=%(refname)",
                "refs/apk2/proposals/",
            ],
        )
    }
}

struct GitTrace(PathBuf);

impl GitTrace {
    fn new(repo: &Repo) -> Self {
        let path = repo.root.with_extension("git-shim");
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn trace_file(&self) -> PathBuf {
        self.0.join("git-trace")
    }
}

impl Drop for GitTrace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn git_trace(trace: &GitTrace, mut command: Command, batch_fault: &str) -> Command {
    let shim = trace.0.join("git");
    fs::write(
        &shim,
        r#"#!/bin/sh
if test "$1" = cat-file; then
    printf '%s\n' "$2" >> "$APK2_TEST_GIT_TRACE"
    if test "$2" = --batch; then
        case "$APK2_TEST_BATCH_FAULT" in
            truncated)
                IFS= read -r oid
                printf '%s blob 5\nxy' "$oid"
                exit 0
                ;;
            failed-exit)
                "$APK2_TEST_REAL_GIT" "$@"
                exit 9
                ;;
        esac
    fi
fi
if test "$1" = update-ref && test "$2" = --stdin && test -n "$APK2_TEST_ADVANCE_SOURCE"; then
    "$APK2_TEST_REAL_GIT" update-ref refs/heads/source "$APK2_TEST_ADVANCE_SOURCE" || exit 99
fi
exec "$APK2_TEST_REAL_GIT" "$@"
"#,
    )
    .unwrap();
    fs::set_permissions(&shim, fs::Permissions::from_mode(0o700)).unwrap();
    let real_git = Command::new("/bin/sh")
        .args(["-c", "command -v git"])
        .output()
        .unwrap();
    assert!(real_git.status.success());
    let real_git = String::from_utf8(real_git.stdout).unwrap();
    let old_path = std::env::var_os("PATH").unwrap();
    let mut executable_path = vec![trace.0.clone()];
    executable_path.extend(std::env::split_paths(&old_path));
    command
        .env("PATH", std::env::join_paths(executable_path).unwrap())
        .env("APK2_TEST_REAL_GIT", real_git.trim())
        .env("APK2_TEST_GIT_TRACE", trace.trace_file())
        .env("APK2_TEST_BATCH_FAULT", batch_fault);
    command
}

#[test]
fn reads_binary_empty_and_executable_blobs_in_one_git_process() {
    let repo = Repo::new();
    let bytes = [0, 10, 255, 13].repeat(64 * 1024);
    fs::write(repo.root.join("binary-a"), &bytes).unwrap();
    fs::write(repo.root.join("binary-b"), &bytes).unwrap();
    fs::write(repo.root.join("empty"), []).unwrap();
    fs::write(repo.root.join("executable"), "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(
        repo.root.join("executable"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    let mut command = repo.gate_command(
        &repo.root, "github.com/vfi64/apk2", &["binary-a", "binary-b", "empty", "executable"],
        "cmp binary-a binary-b && cmp binary-a \"$1\" && test ! -s empty && test -f empty && ./executable",
    );
    command.arg("checker").arg(repo.root.join("binary-a"));
    let trace = GitTrace::new(&repo);
    outcome(git_trace(&trace, command, "").output().unwrap(), 0, "PASS");
    assert_eq!(fs::read_to_string(trace.trace_file()).unwrap(), "--batch\n");
}

#[test]
fn fails_before_running_checker_when_batch_is_truncated_or_exits_unsuccessfully() {
    for (fault, diagnostic) in [("truncated", "truncated"), ("failed-exit", "exited")] {
        let repo = Repo::new();
        let command =
            repo.gate_command(&repo.root, "github.com/vfi64/apk2", &["selected"], "exit 1");
        let trace = GitTrace::new(&repo);
        let result = git_trace(&trace, command, fault).output().unwrap();
        let stderr = String::from_utf8_lossy(&result.stderr).into_owned();
        outcome(result, 2, "ERROR");
        assert!(
            stderr.contains("git cat-file") && stderr.contains(diagnostic),
            "{stderr}"
        );
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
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
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn outcome(output: Output, code: i32, state: &str) -> String {
    let report = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        output.status.code(),
        Some(code),
        "report: {report}\nstderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        report.contains(&format!("\"state\":\"{state}\"")),
        "{report}"
    );
    report
}

fn report_string(report: &str, field: &str) -> String {
    report
        .split(&format!("\"{field}\":\""))
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .to_owned()
}

#[test]
fn checks_only_the_selected_tree_and_preserves_foreign_staging() {
    let repo = Repo::new();
    fs::write(repo.root.join("selected"), "changed\n").unwrap();
    fs::write(repo.root.join("dependency"), "required\n").unwrap();
    fs::write(repo.root.join("unrelated"), "foreign staged\n").unwrap();
    git(&repo.root, &["add", "--", "unrelated"]);
    let index = fs::read(repo.root.join(".git/index")).unwrap();
    let checker = "test -f dependency && grep -qx baseline unrelated && grep -qx changed selected && test \"$(wc -c < selected)\" -eq 8";
    assert!(Command::new("/bin/sh")
        .args(["-c", "test -f dependency"])
        .current_dir(&repo.root)
        .status()
        .unwrap()
        .success());

    let bad = outcome(
        repo.gate(&repo.root, "github.com/vfi64/apk2", &["selected"], checker),
        1,
        "REJECTED",
    );
    let good = outcome(
        repo.gate(
            &repo.root,
            "github.com/vfi64/apk2",
            &["selected", "dependency"],
            &format!("{checker} && printf check > generated"),
        ),
        0,
        "PASS",
    );
    let expected = git(&repo.root, &["rev-parse", "HEAD"]);
    assert!(good.contains(&expected));
    let tree = |report: &str| {
        report
            .split("\"tree\":\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .to_owned()
    };
    assert_ne!(tree(&bad), tree(&good));
    assert_eq!(
        git(
            &repo.root,
            &["show", &format!("{}:dependency", tree(&good))]
        ),
        "required"
    );
    assert_eq!(
        git(&repo.root, &["show", &format!("{}:unrelated", tree(&good))]),
        "baseline"
    );
    let staged = git(&repo.root, &["diff", "--cached", "--name-only"]);
    assert_eq!(staged, "unrelated");
    assert_eq!(fs::read(repo.root.join(".git/index")).unwrap(), index);
    assert!(!repo.root.join("generated").exists());
    assert_eq!(git(&repo.root, &["rev-parse", "HEAD"]), repo.base);
}

#[test]
fn accepts_equivalent_github_origin_spellings_from_a_subdirectory() {
    let repo = Repo::new();
    let child = repo.root.join("child");
    fs::create_dir(&child).unwrap();
    for url in [
        "https://github.com/VFI64/Apk2.git",
        "git@github.com:vfi64/apk2.git",
        "ssh://git@github.com/vfi64/apk2.git",
        "ssh://git@github.com:22/vfi64/apk2.git",
    ] {
        git(&repo.root, &["remote", "set-url", "origin", url]);
        outcome(
            repo.gate(&child, "github.com/vfi64/apk2", &["selected"], "exit 0"),
            0,
            "PASS",
        );
    }
}

#[test]
fn blocks_a_foreign_root() {
    let repo = Repo::new();
    let nested = repo.root.join("nested");
    fs::create_dir(&nested).unwrap();
    git(&nested, &["init", "-q"]);
    outcome(
        repo.gate(&nested, "github.com/vfi64/apk2", &["selected"], "exit 0"),
        3,
        "BLOCKED",
    );
}

#[test]
fn blocks_a_different_github_identity_and_nonstandard_ssh_ports() {
    let repo = Repo::new();
    outcome(
        repo.gate(&repo.root, "github.com/other/apk2", &["selected"], "exit 0"),
        3,
        "BLOCKED",
    );
    git(
        &repo.root,
        &[
            "remote",
            "set-url",
            "origin",
            "ssh://git@github.com:2222/vfi64/apk2.git",
        ],
    );
    outcome(
        repo.gate(&repo.root, "github.com/vfi64/apk2", &["selected"], "exit 0"),
        3,
        "BLOCKED",
    );
}

#[test]
fn distinguishes_checker_error_from_a_failed_check() {
    let repo = Repo::new();
    outcome(
        repo.gate(&repo.root, "github.com/vfi64/apk2", &["selected"], "exit 2"),
        2,
        "ERROR",
    );
}

#[test]
fn refuses_a_tree_with_a_symlink_before_running_the_checker() {
    let repo = Repo::new();
    std::os::unix::fs::symlink("selected", repo.root.join("link")).unwrap();
    outcome(
        repo.gate(&repo.root, "github.com/vfi64/apk2", &["link"], "exit 0"),
        2,
        "ERROR",
    );
}

#[test]
fn proposes_exact_checked_tree_and_preserves_source_checkout() {
    let repo = Repo::new();
    fs::write(repo.root.join("selected"), "checked candidate\n").unwrap();
    fs::write(repo.root.join("unrelated"), "foreign staged\n").unwrap();
    git(&repo.root, &["add", "--", "unrelated"]);
    let index = fs::read(repo.root.join(".git/index")).unwrap();
    let report = outcome(
        repo.propose(
            "trial",
            "Propose change",
            "grep -qx 'checked candidate' selected && grep -qx baseline unrelated",
        ),
        0,
        "PASS",
    );
    assert_eq!(report_string(&report, "outcome"), "DONE");
    let commit = report_string(&report, "commit");
    assert_eq!(
        git(&repo.root, &["rev-parse", "refs/apk2/proposals/trial"]),
        commit
    );
    assert_eq!(
        git(&repo.root, &["rev-parse", &format!("{commit}^{{tree}}")]),
        report_string(&report, "tree")
    );
    assert_eq!(
        git(&repo.root, &["show", "-s", "--format=%P", &commit]),
        repo.base
    );
    assert_eq!(
        git(&repo.root, &["show", &format!("{commit}:selected")]),
        "checked candidate"
    );
    assert_eq!(
        git(&repo.root, &["show", &format!("{commit}:unrelated")]),
        "baseline"
    );
    assert_eq!(git(&repo.root, &["rev-parse", "HEAD"]), repo.base);
    assert_eq!(fs::read(repo.root.join(".git/index")).unwrap(), index);
    assert_eq!(
        fs::read_to_string(repo.root.join("selected")).unwrap(),
        "checked candidate\n"
    );
    assert_eq!(
        fs::read_to_string(repo.root.join("unrelated")).unwrap(),
        "foreign staged\n"
    );
}

#[test]
fn rechecks_identical_proposal_and_blocks_different_messages_or_trees() {
    let repo = Repo::new();
    fs::write(repo.root.join("selected"), "first\n").unwrap();
    let initial = outcome(
        repo.propose("trial", "Begin\n\nDetails", "exit 0"),
        0,
        "PASS",
    );
    let commit = report_string(&initial, "commit");
    outcome(
        repo.propose("trial", "Begin\n\nDetails", "exit 1"),
        1,
        "REJECTED",
    );
    let again = outcome(
        repo.propose("trial", "Begin\n\nDetails", "exit 0"),
        0,
        "PASS",
    );
    assert_eq!(report_string(&again, "outcome"), "NOOP");
    assert_eq!(report_string(&again, "commit"), commit);
    outcome(
        repo.propose("trial", "Different message", "exit 0"),
        3,
        "BLOCKED",
    );
    fs::write(repo.root.join("selected"), "second\n").unwrap();
    outcome(
        repo.propose("trial", "Begin\n\nDetails", "exit 0"),
        3,
        "BLOCKED",
    );
    assert_eq!(
        git(&repo.root, &["rev-parse", "refs/apk2/proposals/trial"]),
        commit
    );
}

#[test]
fn failed_or_crashed_checker_creates_no_proposal() {
    let repo = Repo::new();
    outcome(repo.propose("reject", "Change", "exit 1"), 1, "REJECTED");
    outcome(repo.propose("error", "Change", "exit 2"), 2, "ERROR");
    assert!(repo.proposal_refs().is_empty());
}

fn advanced_commit(repo: &Repo) -> String {
    let tree = git(&repo.root, &["rev-parse", "HEAD^{tree}"]);
    git(
        &repo.root,
        &[
            "commit-tree",
            &tree,
            "-p",
            &repo.base,
            "-m",
            "Concurrent advance",
        ],
    )
}

fn outcome_with_diagnostic(output: Output, code: i32, state: &str, diagnostic: &str) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let report = outcome(output, code, state);
    assert!(stderr.contains(diagnostic), "{stderr}");
    report
}

#[test]
fn refuses_to_publish_after_source_ref_moves_during_check() {
    let repo = Repo::new();
    let advance = advanced_commit(&repo);
    let checker = format!(
        "git -C \"$1\" update-ref refs/heads/source {advance} {}",
        repo.base
    );
    outcome_with_diagnostic(
        repo.propose("stale", "Should not publish", &checker),
        2,
        "ERROR",
        "ref:refs/heads/source",
    );
    assert_eq!(
        git(&repo.root, &["rev-parse", "refs/heads/source"]),
        advance
    );
    assert!(repo.proposal_refs().is_empty());
}

#[test]
fn refuses_to_publish_when_source_ref_moves_after_the_check() {
    let repo = Repo::new();
    let advance = advanced_commit(&repo);
    let trace = GitTrace::new(&repo);
    let command = repo.propose_command("stale", "Should not publish", "exit 0");
    let output = git_trace(&trace, command, "")
        .env("APK2_TEST_ADVANCE_SOURCE", &advance)
        .output()
        .unwrap();
    outcome_with_diagnostic(
        output,
        3,
        "BLOCKED",
        "source or proposal ref changed before publication",
    );
    assert_eq!(
        git(&repo.root, &["rev-parse", "refs/heads/source"]),
        advance
    );
    assert!(repo.proposal_refs().is_empty());
}

#[test]
fn refuses_invalid_names_and_symbolic_proposal_refs() {
    let repo = Repo::new();
    outcome(repo.propose("../escaped", "Change", "exit 2"), 3, "BLOCKED");
    assert!(repo.proposal_refs().is_empty());
    git(
        &repo.root,
        &[
            "symbolic-ref",
            "refs/apk2/proposals/trial",
            "refs/heads/source",
        ],
    );
    outcome(repo.propose("trial", "Change", "exit 0"), 3, "BLOCKED");
    assert_eq!(
        git(&repo.root, &["symbolic-ref", "refs/apk2/proposals/trial"]),
        "refs/heads/source"
    );
    assert_eq!(git(&repo.root, &["rev-parse", "HEAD"]), repo.base);
}

#[test]
fn errors_when_the_checker_changes_the_source_checkout() {
    let repo = Repo::new();
    let report = outcome_with_diagnostic(
        repo.propose(
            "trial",
            "Do not publish",
            "grep -qx baseline selected && printf 'later edit\\n' > \"$1/selected\"",
        ),
        2,
        "ERROR",
        "apk2: source checkout changed during the check: selected",
    );
    assert_eq!(report_string(&report, "base"), repo.base);
    assert_eq!(
        report_string(&report, "tree"),
        git(&repo.root, &["rev-parse", "HEAD^{tree}"])
    );
    assert!(repo.proposal_refs().is_empty());
    assert_eq!(
        fs::read_to_string(repo.root.join("selected")).unwrap(),
        "later edit\n"
    );
}

fn ignored_config(repo: &Repo) -> PathBuf {
    fs::write(repo.root.join(".git/info/exclude"), "Config/\n").unwrap();
    fs::create_dir(repo.root.join("Config")).unwrap();
    let config = repo.root.join("Config/settings");
    fs::write(&config, "old\n").unwrap();
    config
}

#[test]
fn errors_when_the_checker_changes_an_ignored_file() {
    let repo = Repo::new();
    let config = ignored_config(&repo);
    outcome_with_diagnostic(
        repo.propose(
            "trial",
            "Do not publish",
            "printf 'new config' > \"$1/Config/settings\"",
        ),
        2,
        "ERROR",
        "Config/settings",
    );
    assert_eq!(fs::read_to_string(config).unwrap(), "new config");
    assert!(repo.proposal_refs().is_empty());
}

#[test]
fn errors_when_the_checker_stages_a_file_in_the_source_index() {
    let repo = Repo::new();
    fs::write(repo.root.join("unrelated"), "to be staged\n").unwrap();
    outcome_with_diagnostic(
        repo.propose("trial", "Do not publish", "git -C \"$1\" add -- unrelated"),
        2,
        "ERROR",
        "index:unrelated",
    );
    assert_eq!(
        git(&repo.root, &["diff", "--cached", "--name-only"]),
        "unrelated"
    );
    assert!(repo.proposal_refs().is_empty());
}

#[test]
fn errors_when_the_checker_creates_a_branch_even_if_the_check_rejects() {
    let repo = Repo::new();
    outcome_with_diagnostic(
        repo.propose(
            "trial",
            "Do not publish",
            "git -C \"$1\" branch created && exit 1",
        ),
        2,
        "ERROR",
        "ref:refs/heads/created",
    );
    assert_eq!(
        git(&repo.root, &["rev-parse", "refs/heads/created"]),
        repo.base
    );
    assert!(repo.proposal_refs().is_empty());
}

#[test]
fn errors_when_the_checker_rewrites_an_already_modified_file() {
    let repo = Repo::new();
    fs::write(repo.root.join("unrelated"), "edit A\n").unwrap();
    outcome_with_diagnostic(
        repo.propose(
            "trial",
            "Do not publish",
            "printf 'edit B\\n' > \"$1/unrelated\"",
        ),
        2,
        "ERROR",
        "unrelated",
    );
    assert_eq!(
        fs::read_to_string(repo.root.join("unrelated")).unwrap(),
        "edit B\n"
    );
    assert!(repo.proposal_refs().is_empty());
}

#[test]
fn passes_when_the_checker_leaves_a_dirty_source_checkout_unchanged() {
    let repo = Repo::new();
    let config = ignored_config(&repo);
    fs::write(repo.root.join("unrelated"), "existing edit\n").unwrap();
    outcome(repo.propose("trial", "Publish", "exit 0"), 0, "PASS");
    assert_eq!(fs::read_to_string(config).unwrap(), "old\n");
    assert_eq!(repo.proposal_refs(), "refs/apk2/proposals/trial");
}

#[test]
fn reports_only_twenty_changed_paths_and_quotes_line_breaks() {
    let repo = Repo::new();
    let checker = r#"
        cd "$1" && printf data > '00
newline' || exit 99
        for number in 01 02 03 04 05 06 07 08 09 10 11 12 13 14 15 16 17 18 19 20 21; do
            printf data > "$number" || exit 99
        done
    "#;
    let output = repo.propose("trial", "Do not publish", checker);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    outcome(output, 2, "ERROR");
    let changes = stderr
        .trim_end()
        .strip_prefix("apk2: source checkout changed during the check: ")
        .unwrap()
        .split(", ")
        .collect::<Vec<_>>();
    assert_eq!(changes.len(), 21);
    assert_eq!(changes[0], "00\\nnewline");
    assert_eq!(changes[19], "19");
    assert_eq!(changes[20], "… and 2 more");
    assert!(repo.proposal_refs().is_empty());
}

#[test]
fn similar_tag_names_do_not_shadow_proposal_refs() {
    let repo = Repo::new();
    git(
        &repo.root,
        &[
            "update-ref",
            "refs/tags/refs/apk2/proposals/trial",
            &repo.base,
        ],
    );
    outcome(repo.propose("trial", "Change", "exit 0"), 0, "PASS");
    assert_eq!(repo.proposal_refs(), "refs/apk2/proposals/trial");
}
