use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static FIXTURE: AtomicUsize = AtomicUsize::new(0);
const POLICY: &str = "schema = 1\nidentity = 'github.com/example/pilot'\nprotected = ['.apk2/', '.github/workflows/']\n[hook]\ndeny = [['git', 'commit'], ['git', 'push']]\nallow = [['git', 'push', 'origin', 'refs/apk2/proposals/*:refs/heads/apk2/*']]\n";
const CHECK: &str = "[checks.unit]\nrun = ['sh', '-c', 'exit 0']\n";

struct Repo(PathBuf);

impl Repo {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "apk2-policy-{}-{}",
            std::process::id(),
            FIXTURE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let repo = Repo(root.canonicalize().unwrap());
        repo.git(&["init", "-qb", "main"]);
        repo.git(&[
            "remote",
            "add",
            "origin",
            "https://github.com/example/pilot.git",
        ]);
        fs::write(repo.0.join("input"), "sample\n").unwrap();
        repo.commit();
        repo
    }

    fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .current_dir(&self.0)
            .args([
                "-c",
                "user.name=Fixture",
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
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn commit(&self) {
        self.git(&["add", "--", "."]);
        self.git(&["commit", "-qm", "Fixture"]);
    }

    fn policy(&self, text: &str) {
        fs::create_dir_all(self.0.join(".apk2")).unwrap();
        fs::write(self.0.join(".apk2/policy.toml"), text).unwrap();
    }

    fn gate(&self, args: &[&str]) -> Output {
        self.apk2(
            &[
                "gate",
                "--root",
                self.0.to_str().unwrap(),
                "--identity",
                "github.com/example/pilot",
                "--base",
                &self.git(&["rev-parse", "HEAD"]),
            ],
            args,
        )
    }

    fn apk2(&self, base: &[&str], args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_apk2"))
            .current_dir(&self.0)
            .args(base)
            .args(args)
            .output()
            .unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn report(output: Output, code: i32, state: &str) -> Value {
    assert_eq!(
        output.status.code(),
        Some(code),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["state"], state, "{value}");
    value
}

#[test]
fn rejects_missing_malformed_unknown_and_mismatched_policy() {
    let repo = Repo::new();
    report(repo.gate(&["--path", "input"]), 3, "BLOCKED");
    for (policy, field) in [
        ("schema [".to_owned(), "policy"),
        (format!("unknown = true\n{POLICY}"), "unknown"),
        (POLICY.replace("schema = 1", "schema = 2"), "schema"),
        (POLICY.replace("example/pilot", "example/other"), "identity"),
        (
            format!("{POLICY}[checks.empty]\nrun = []\n"),
            "checks.empty.run",
        ),
        (format!("{POLICY}{CHECK}extra = true\n"), "extra"),
    ] {
        repo.policy(&policy);
        repo.commit();
        let output = repo.gate(&["--path", "input"]);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(".apk2/policy.toml:") && stderr.contains(field),
            "{stderr}"
        );
        report(output, 3, "BLOCKED");
    }
}

#[test]
fn policy_is_read_from_the_basis_even_with_dirty_policy() {
    let repo = Repo::new();
    repo.policy(&format!("{POLICY}{CHECK}"));
    repo.commit();
    let blob = repo.git(&["rev-parse", "HEAD:.apk2/policy.toml"]);
    repo.policy("invalid in checkout");
    let value = report(repo.gate(&["--path", "input"]), 0, "PASS");
    assert_eq!(value["policy"], blob);
    assert_eq!(
        value["checks"],
        serde_json::json!([{"name":"unit","exit":0}])
    );
}

#[test]
fn checks_run_in_file_order_and_stop_at_first_failure() {
    let repo = Repo::new();
    repo.policy(&format!("{POLICY}[checks.z_first]\nrun = ['sh', '-c', 'exit 0']\n[checks.a_last]\nrun = ['sh', '-c', 'exit 1']\n"));
    repo.commit();
    let value = report(repo.gate(&["--path", "input"]), 1, "REJECTED");
    assert_eq!(
        value["checks"],
        serde_json::json!([{"name":"z_first","exit":0},{"name":"a_last","exit":1}])
    );
    let value = report(
        repo.gate(&["--path", "input", "--check", "a_last"]),
        1,
        "REJECTED",
    );
    assert_eq!(
        value["checks"],
        serde_json::json!([{"name":"a_last","exit":1}])
    );
    repo.policy(&format!("{POLICY}[checks.z_first]\nrun = ['sh', '-c', 'exit 3']\n[checks.a_last]\nrun = ['sh', '-c', 'exit 0']\n"));
    repo.commit();
    let value = report(repo.gate(&["--path", "input"]), 2, "ERROR");
    assert_eq!(
        value["checks"],
        serde_json::json!([{"name":"z_first","exit":3}])
    );
}

#[test]
fn unknown_or_missing_check_is_blocked() {
    let repo = Repo::new();
    repo.policy(POLICY);
    repo.commit();
    report(repo.gate(&["--path", "input"]), 3, "BLOCKED");
    repo.policy(&format!("{POLICY}{CHECK}"));
    repo.commit();
    report(
        repo.gate(&["--path", "input", "--check", "unknown"]),
        3,
        "BLOCKED",
    );
}

#[test]
fn protected_paths_require_a_separate_explicit_proposal() {
    let repo = Repo::new();
    repo.policy(&format!("{POLICY}{CHECK}"));
    fs::create_dir_all(repo.0.join(".github/workflows")).unwrap();
    repo.commit();
    fs::write(repo.0.join(".github/workflows/new.yml"), "name: example\n").unwrap();
    for path in [".github/workflows/new.yml", ".github"] {
        report(repo.gate(&["--path", path]), 3, "BLOCKED");
    }
    let accepted = report(
        repo.gate(&["--path", ".github/workflows/new.yml", "--protected-change"]),
        0,
        "PASS",
    );
    assert_eq!(accepted["protected_change"], true);
    report(
        repo.gate(&[
            "--path",
            ".github/workflows/new.yml",
            "--path",
            "input",
            "--protected-change",
        ]),
        3,
        "BLOCKED",
    );
    report(
        repo.gate(&[
            "--path",
            ".github/workflows/new.yml",
            "--",
            "/bin/sh",
            "-c",
            "exit 0",
        ]),
        3,
        "BLOCKED",
    );
}

#[test]
fn task_uses_head_policy_defaults_without_origin_head() {
    let repo = Repo::new();
    repo.policy(&format!(
        "note = 'TASK.md'\naccepted_ref = 'refs/heads/main'\n{POLICY}"
    ));
    fs::write(repo.0.join("TASK.md"), "## Goal and acceptance\n- Check passes\n## Decisions\n| Decision | Reason | Decided by | Evidence |\n| --- | --- | --- | --- |\n| Run | Ready | Owner | check |\n## Scope of approval\nAllowed:\n- Run tests\nNot allowed:\n- Merge\n## Next step\n- Review\n").unwrap();
    repo.commit();
    repo.policy("uncommitted and invalid");
    report(repo.apk2(&["task", "check"], &[]), 0, "PASS");
    let view = repo.apk2(&["task", "view"], &[]);
    assert!(
        view.status.success(),
        "{}",
        String::from_utf8_lossy(&view.stderr)
    );
    assert!(String::from_utf8_lossy(&view.stdout).contains("accepted — Run"));
    report(
        repo.apk2(&["task", "check"], &["--accepted-at", "refs/heads/missing"]),
        3,
        "BLOCKED",
    );
}

#[test]
fn ignores_remote_tracking_refs_but_still_checks_local_branches() {
    let repo = Repo::new();
    let root = repo.0.to_str().unwrap();
    for (name, code, state) in [
        ("refs/remotes/origin/x", 0, "PASS"),
        ("refs/heads/x", 2, "ERROR"),
    ] {
        report(
            repo.gate(&[
                "--path",
                "input",
                "--",
                "/bin/sh",
                "-c",
                "git -C \"$1\" update-ref \"$2\" HEAD",
                "checker",
                root,
                name,
            ]),
            code,
            state,
        );
    }
}

#[test]
fn init_creates_only_missing_files_and_keeps_mtimes_on_retry() {
    let repo = Repo::new();
    repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    repo.git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
    ]);
    fs::create_dir(repo.0.join(".claude")).unwrap();
    fs::write(
        repo.0.join(".claude/settings.json"),
        "{\"existing\":true}\n",
    )
    .unwrap();
    let args = [
        "init",
        "--root",
        repo.0.to_str().unwrap(),
        "--identity",
        "github.com/example/pilot",
    ];
    let first = report(repo.apk2(&args, &[]), 0, "PASS");
    assert_eq!(first["created"].as_array().unwrap().len(), 4);
    assert_eq!(
        first["skipped"],
        serde_json::json!([".claude/settings.json"])
    );
    assert!(fs::read_to_string(repo.0.join(".apk2/policy.toml"))
        .unwrap()
        .contains("accepted_ref = \"refs/remotes/origin/main\""));
    let rules = fs::read_to_string(repo.0.join(".apk2/AGENT_RULES.md")).unwrap();
    for rule in [
        "- Write the next step without a pull request number.",
        "- To change an open proposal, use `apk2 propose --revise` with the same name.",
        "- After the owner merges, run `apk2 sync` before further work.",
    ] {
        assert!(rules.lines().any(|line| line == rule), "{rule}");
    }
    let files = [
        ".apk2/policy.toml",
        "TASK.md",
        ".apk2/AGENT_RULES.md",
        ".claude/settings.json",
    ];
    let snapshot = || {
        files.map(|path| {
            let path = repo.0.join(path);
            (
                fs::read(&path).unwrap(),
                fs::metadata(path).unwrap().modified().unwrap(),
            )
        })
    };
    let before = snapshot();
    let second = report(repo.apk2(&args, &[]), 0, "PASS");
    assert_eq!(second["created"], serde_json::json!([]));
    let skipped = files.into_iter().chain([".gitignore"]).collect::<Vec<_>>();
    assert_eq!(second["skipped"], serde_json::json!(skipped));
    assert_eq!(snapshot(), before);
    repo.commit();
    report(repo.apk2(&["task", "check"], &[]), 0, "PASS");

    let fresh = Repo::new();
    report(
        fresh.apk2(
            &[
                "init",
                "--root",
                fresh.0.to_str().unwrap(),
                "--identity",
                "github.com/example/pilot",
            ],
            &[],
        ),
        0,
        "PASS",
    );
    let settings: Value =
        serde_json::from_slice(&fs::read(fresh.0.join(".claude/settings.json")).unwrap()).unwrap();
    assert_eq!(
        settings["hooks"]["PreToolUse"][0]["hooks"][0]["command"],
        "apk2 hook claude || exit 2"
    );
}

#[test]
fn claude_hook_checks_committed_policy_and_blocks_disallowed_commands() {
    use std::io::Write;
    use std::process::Stdio;
    let repo = Repo::new();
    let hook = |tool: &str, command: &str, code: i32| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_apk2"))
            .current_dir(&repo.0)
            .args(["hook", "claude"])
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(
                serde_json::json!({"tool_name":tool,"tool_input":{"command":command}})
                    .to_string()
                    .as_bytes(),
            )
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(code),
            "{command}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    hook("Read", "git commit", 0);
    hook("Bash", "echo harmless", 2);
    repo.policy(POLICY);
    repo.commit();
    repo.policy("invalid in checkout");
    for (command, code) in [
        ("git -C x commit", 2),
        ("echo a && git push --force origin main", 2),
        (
            "git push origin 'refs/apk2/proposals/unit:refs/heads/apk2/unit'",
            0,
        ),
        (
            "git push origin +refs/apk2/proposals/unit:refs/heads/apk2/unit",
            2,
        ),
        (
            "git push origin refs/apk2/proposals/unit:refs/heads/apk2/unit refs/heads/main",
            2,
        ),
        ("echo 'git commit' | cat", 0),
        ("echo x || git -c a=b commit", 2),
        ("printf a; git commit", 2),
        ("gh api repos/o/r/pulls/3/merge -X PUT", 2),
        ("gh api -XPUT repos/o/r/pulls/3/merge", 2),
        ("gh api --method=PUT repos/o/r/pulls/3/merge", 2),
        ("gh api repos/o/r/merges -f base=main -f head=x", 2),
        ("/usr/bin/gh api repos/o/r/pulls/3/merge -X PUT", 2),
        (
            "gh api repos/o/r/pulls/3 --jq '.state' -H 'Accept: application/json' --paginate",
            0,
        ),
        ("echo x\ngit commit", 2),
    ] {
        hook("Bash", command, code);
    }
}

#[test]
fn a_manual_checker_cannot_replace_committed_checks() {
    let repo = Repo::new();
    repo.policy(&format!(
        "{POLICY}[checks.unit]\nrun = ['sh', '-c', 'exit 1']\n"
    ));
    repo.commit();
    repo.git(&["config", "user.name", "Fixture"]);
    repo.git(&["config", "user.email", "fixture@example.invalid"]);
    fs::write(repo.0.join("input"), "updated\n").unwrap();
    let manual = ["--path", "input", "--", "/usr/bin/true"];
    let gate = repo.gate(&manual);
    let base = repo.git(&["rev-parse", "HEAD"]);
    let proposal = repo.apk2(
        &[
            "propose",
            "--root",
            repo.0.to_str().unwrap(),
            "--identity",
            "github.com/example/pilot",
            "--base",
            &base,
            "--source-ref",
            "refs/heads/main",
            "--proposal",
            "manual",
            "--message",
            "Manual check",
        ],
        &manual,
    );
    assert_eq!(
        [gate.status.code(), proposal.status.code()],
        [Some(3), Some(3)]
    );
    for result in [gate, proposal] {
        let diagnostics = String::from_utf8_lossy(&result.stderr).into_owned();
        report(result, 3, "BLOCKED");
        assert!(
            diagnostics.contains("policy present: omit `-- checker` to run the committed checks"),
            "{diagnostics}"
        );
    }
    assert!(repo
        .git(&["for-each-ref", "refs/apk2/proposals/"])
        .is_empty());
    report(repo.gate(&["--path", "input"]), 1, "REJECTED");
}

fn propose(repo: &Repo, name: &str, message: &str, more: &[&str]) -> Output {
    repo.apk2(
        &[
            "propose",
            "--root",
            repo.0.to_str().unwrap(),
            "--identity",
            "github.com/example/pilot",
            "--base",
            &repo.git(&["rev-parse", "HEAD"]),
            "--source-ref",
            "refs/heads/main",
            "--proposal",
            name,
            "--message",
            message,
            "--path",
            "input",
        ],
        more,
    )
}

#[test]
fn propose_carries_valid_changed_notes_and_rejects_invalid_notes() {
    let repo = Repo::new();
    let note = "## Goal and acceptance\n- Check passes\n## Decisions\n| Decision | Reason | Decided by | Evidence |\n| --- | --- | --- | --- |\n| none so far | none so far | none so far | none so far |\n## Scope of approval\nAllowed:\n- Test\nNot allowed:\n- Merge\n## Next step\n- Ask\n";
    repo.git(&["config", "user.name", "Fixture"]);
    repo.git(&["config", "user.email", "fixture@example.invalid"]);
    repo.policy(&format!(
        "note='TASK.md'\naccepted_ref='refs/heads/main'\n{POLICY}{CHECK}"
    ));
    fs::write(repo.0.join("TASK.md"), note).unwrap();
    repo.commit();
    fs::write(repo.0.join("input"), "updated\n").unwrap();
    let value = report(propose(&repo, "unchanged", "Edit", &[]), 0, "PASS");
    assert_eq!(value["note_included"], false);
    assert_eq!(
        repo.git(&["show", "refs/apk2/proposals/unchanged:TASK.md"]),
        note.trim()
    );

    report(
        repo.apk2(
            &["task", "decide"],
            &[
                "--decision",
                "Go",
                "--reason",
                "Ready",
                "--by",
                "example",
                "--evidence",
                "Review",
            ],
        ),
        0,
        "PASS",
    );
    let value = report(propose(&repo, "changed", "Edit", &[]), 0, "PASS");
    assert_eq!(value["note_included"], true);
    assert!(repo
        .git(&["show", "refs/apk2/proposals/changed:TASK.md"])
        .contains("| Go | Ready | example | Review |"));

    fs::write(repo.0.join("TASK.md"), "## Incomplete\n").unwrap();
    let output = propose(&repo, "invalid", "Edit", &[]);
    assert!(String::from_utf8_lossy(&output.stderr).contains("missing heading"));
    report(output, 3, "BLOCKED");
    assert!(repo
        .git(&["for-each-ref", "refs/apk2/proposals/invalid"])
        .is_empty());
}

#[test]
fn revise_extends_the_proposal_and_pushes_without_force() {
    let repo = Repo::new();
    repo.git(&["config", "user.name", "Fixture"]);
    repo.git(&["config", "user.email", "fixture@example.invalid"]);
    repo.policy(&format!("{POLICY}{CHECK}"));
    repo.commit();
    report(
        propose(&repo, "missing", "Edit", &["--revise"]),
        3,
        "BLOCKED",
    );
    let base = repo.git(&["rev-parse", "HEAD"]);
    let before_base = repo.git(&["rev-parse", "HEAD^"]);
    repo.git(&["update-ref", "refs/apk2/proposals/foreign", &before_base]);
    report(
        propose(&repo, "foreign", "Edit", &["--revise"]),
        3,
        "BLOCKED",
    );
    fs::write(repo.0.join("input"), "first\n").unwrap();
    let original = report(propose(&repo, "rev", "Edit", &[]), 0, "PASS");
    let original = original["commit"].as_str().unwrap();
    assert_eq!(repo.git(&["rev-parse", "refs/apk2/proposals/rev^"]), base);
    let fixture = Repo::new();
    let bare = fixture.0.join("remote.git");
    let url = bare.to_str().unwrap();
    repo.git(&["init", "--bare", url]);
    repo.git(&["remote", "set-url", "--push", "origin", url]);
    let transfer = "refs/apk2/proposals/rev:refs/heads/apk2/rev";
    repo.git(&["push", "origin", transfer]);
    fs::write(repo.0.join("input"), "second\n").unwrap();
    report(propose(&repo, "rev", "Edit", &[]), 3, "BLOCKED");
    let revised = report(propose(&repo, "rev", "Revised", &["--revise"]), 0, "PASS");
    assert_eq!(revised["outcome"], "DONE");
    assert_eq!(
        repo.git(&["rev-parse", "refs/apk2/proposals/rev^"]),
        original
    );
    repo.git(&["push", "origin", transfer]);
    assert_eq!(
        repo.git(&["--git-dir", url, "rev-parse", "refs/heads/apk2/rev"]),
        revised["commit"].as_str().unwrap()
    );
    let no_change = report(propose(&repo, "rev", "Revised", &["--revise"]), 0, "PASS");
    assert_eq!(no_change["outcome"], "NOOP");
    assert_eq!(no_change["commit"], revised["commit"]);
    fs::write(repo.0.join("input"), "third\n").unwrap();
    report(propose(&repo, "rev", "Third", &["--revise"]), 0, "PASS");
    assert_eq!(
        repo.git(&["rev-parse", "refs/apk2/proposals/rev^"]),
        revised["commit"].as_str().unwrap()
    );
    repo.git(&["push", "origin", transfer]);
}

#[test]
fn sync_accepts_merged_copies_and_preserves_a_divergent_checkout() {
    use std::os::unix::fs::PermissionsExt;

    let repo = Repo::new();
    let remote = Repo::new();
    let bare = remote.0.join("origin.git");
    let bin = remote.0.join("bin");
    fs::create_dir(&bin).unwrap();
    let shim = bin.join("git");
    fs::write(
        &shim,
        "#!/bin/sh\ncase \"$1\" in\n  fetch|ls-remote) exec \"$APK2_REAL_GIT\" -c \"url.$APK2_TEST_REMOTE.insteadOf=https://github.com/example/pilot.git\" \"$@\" ;;\nesac\nexec \"$APK2_REAL_GIT\" \"$@\"\n",
    )
    .unwrap();
    fs::set_permissions(&shim, fs::Permissions::from_mode(0o755)).unwrap();
    let real_git = Command::new("sh")
        .args(["-c", "command -v git"])
        .output()
        .unwrap();
    assert!(real_git.status.success());
    let path = std::env::join_paths(
        std::iter::once(bin).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let sync = || {
        Command::new(env!("CARGO_BIN_EXE_apk2"))
            .current_dir(&repo.0)
            .args(["sync", "--root"])
            .arg(&repo.0)
            .args(["--identity", "github.com/example/pilot"])
            .env("PATH", &path)
            .env(
                "APK2_REAL_GIT",
                String::from_utf8_lossy(&real_git.stdout).trim(),
            )
            .env("APK2_TEST_REMOTE", &bare)
            .output()
            .unwrap()
    };

    let (header, hook) = POLICY.split_once("[hook]").unwrap();
    repo.policy(&format!(
        "{header}accepted_ref = 'refs/remotes/origin/main'\n[hook]{hook}{CHECK}"
    ));
    fs::write(repo.0.join(".gitignore"), "private-cache\n").unwrap();
    repo.commit();
    let before = repo.git(&["rev-parse", "HEAD"]);
    remote.git(&["init", "--bare", bare.to_str().unwrap()]);
    repo.git(&["push", bare.to_str().unwrap(), "main:main"]);
    remote.git(&["fetch", bare.to_str().unwrap(), "main"]);
    remote.git(&["checkout", "--detach", "FETCH_HEAD"]);
    fs::write(remote.0.join("input"), "accepted edit\n").unwrap();
    fs::write(remote.0.join("new"), "accepted copy\n").unwrap();
    remote.git(&["add", "--", "input", "new"]);
    remote.git(&["commit", "-m", "Accepted changes"]);
    let after = remote.git(&["rev-parse", "HEAD"]);
    remote.git(&["push", bare.to_str().unwrap(), "HEAD:main"]);
    repo.git(&["fetch", bare.to_str().unwrap(), "main"]);
    repo.git(&["update-ref", "refs/remotes/origin/main", &before]);
    repo.git(&["update-ref", "refs/apk2/proposals/merged", &after]);
    let other = repo.git(&[
        "commit-tree",
        "HEAD^{tree}",
        "-p",
        &before,
        "-m",
        "Unmerged",
    ]);
    repo.git(&["update-ref", "refs/apk2/proposals/unmerged", &other]);
    fs::write(repo.0.join("input"), "accepted edit\n").unwrap();
    fs::write(repo.0.join("private-cache"), "keep ignored bytes\n").unwrap();
    fs::write(repo.0.join("new"), "local bytes\n").unwrap();

    let snapshot = || {
        (
            repo.git(&["for-each-ref", "--format=%(refname) %(objectname)"]),
            repo.git(&["symbolic-ref", "HEAD"]),
            fs::read(repo.0.join(".git/index")).unwrap(),
            fs::read(repo.0.join(".git/FETCH_HEAD")).unwrap(),
            ["input", "new", "private-cache"].map(|file| fs::read(repo.0.join(file)).unwrap()),
        )
    };
    let original = snapshot();
    let blocked = report(sync(), 3, "BLOCKED");
    assert!(blocked["reason"].as_str().unwrap().contains("new"));
    assert_eq!(snapshot(), original);

    fs::write(repo.0.join("new"), "accepted copy\n").unwrap();
    repo.git(&["update-index", "--assume-unchanged", "input"]);
    let original = snapshot();
    let blocked = report(sync(), 3, "BLOCKED");
    assert!(blocked["reason"].as_str().unwrap().contains("input"));
    assert_eq!(snapshot(), original);
    repo.git(&["update-index", "--no-assume-unchanged", "input"]);

    repo.git(&["checkout", "-b", "other"]);
    let original = snapshot();
    let blocked = report(sync(), 3, "BLOCKED");
    assert!(blocked["reason"]
        .as_str()
        .unwrap()
        .contains("HEAD must point"));
    assert_eq!(snapshot(), original);

    repo.git(&["checkout", "main"]);
    repo.git(&["update-ref", "refs/heads/main", &other]);
    let original = snapshot();
    let blocked = report(sync(), 3, "BLOCKED");
    assert!(blocked["reason"]
        .as_str()
        .unwrap()
        .contains("not an ancestor"));
    assert_eq!(snapshot(), original);
    repo.git(&["update-ref", "refs/heads/main", &before]);

    fs::write(repo.0.join("new"), "accepted copy\n").unwrap();
    let pass = report(sync(), 0, "PASS");
    assert_eq!(pass["before"], before);
    assert_eq!(pass["after"], after);
    assert_eq!(
        pass["deleted"],
        serde_json::json!(["refs/apk2/proposals/merged"])
    );
    assert_eq!(
        pass["unmerged"],
        serde_json::json!(["refs/apk2/proposals/unmerged"])
    );
    assert_eq!(
        repo.git(&["rev-parse", "HEAD", "refs/remotes/origin/main"]),
        format!("{after}\n{after}")
    );
    assert_eq!(repo.git(&["status", "--porcelain"]), "");
    assert_eq!(
        repo.git(&[
            "for-each-ref",
            "--format=%(objectname)",
            "refs/apk2/proposals/"
        ]),
        other
    );
    assert_eq!(
        fs::read(repo.0.join("private-cache")).unwrap(),
        b"keep ignored bytes\n"
    );
    let pass = report(sync(), 0, "PASS");
    assert_eq!(pass["before"], after);
    assert_eq!(pass["deleted"], serde_json::json!([]));
}

#[test]
fn s5b_init_creates_gitignore_and_retains_an_existing_one() {
    let repo = Repo::new();
    let init = [
        "init",
        "--root",
        repo.0.to_str().unwrap(),
        "--identity",
        "github.com/example/pilot",
    ];
    let created = report(repo.apk2(&init, &[]), 0, "PASS");
    assert!(created["created"]
        .as_array()
        .unwrap()
        .contains(&Value::from(".gitignore")));
    let ignore = repo.0.join(".gitignore");
    assert_eq!(
        fs::read(&ignore).unwrap(),
        b"__pycache__/\n*.pyc\n.DS_Store\n"
    );
    fs::write(&ignore, b"local-exclusion\n").unwrap();
    let skipped = report(repo.apk2(&init, &[]), 0, "PASS");
    assert!(skipped["skipped"]
        .as_array()
        .unwrap()
        .contains(&Value::from(".gitignore")));
    assert_eq!(fs::read(&ignore).unwrap(), b"local-exclusion\n");
}

#[test]
fn s5b_hook_explains_rejected_proposal_pushes() {
    use std::io::Write;
    use std::process::Stdio;

    let repo = Repo::new();
    repo.policy(POLICY);
    repo.commit();
    let spec = "refs/apk2/proposals/unit:refs/heads/apk2/unit";
    for (command, reason) in [
        (format!("git push origin {spec} -f"), "force"),
        (
            format!("git push --force-with-lease origin {spec}"),
            "force",
        ),
        (format!("git push origin +{spec}"), "force"),
        (format!("git -C . push origin {spec}"), "global Git options"),
        (
            format!("git push origin {spec} --verbose"),
            "extra words or options",
        ),
        (
            format!("apk2 propose --proposal unit && git push origin {spec} 2>&1"),
            "extra words or options",
        ),
    ] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_apk2"))
            .current_dir(&repo.0)
            .args(["hook", "claude"])
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(
                serde_json::json!({"tool_name":"Bash","tool_input":{"command":command}})
                    .to_string()
                    .as_bytes(),
            )
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{command}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains(reason), "{command}: {stderr}");
        assert!(stderr.contains("git push origin refs/apk2/proposals/NAME:refs/heads/apk2/NAME"));
        assert!(stderr.contains("as its own command without extra options"));
    }
}

#[test]
fn s5b_view_recovers_the_proposal_lifecycle_and_sync_preserves_ignored_cache() {
    use std::os::unix::fs::PermissionsExt;

    let repo = Repo::new();
    repo.git(&["config", "user.name", "Fixture"]);
    repo.git(&["config", "user.email", "fixture@example.invalid"]);
    let fixture = Repo::new();
    let bare = fixture.0.join("origin.git");
    let bare = bare.to_str().unwrap();
    fixture.git(&["init", "--bare", bare]);
    repo.git(&["remote", "set-url", "--push", "origin", bare]);
    let alias = format!("url.{bare}.insteadOf=https://github.com/example/pilot.git");
    let bin = fixture.0.join("bin");
    fs::create_dir(&bin).unwrap();
    let shim = bin.join("git");
    fs::write(
        &shim,
        "#!/bin/sh\ncase \"$1\" in\n  fetch|ls-remote) test \"$APK2_TEST_NETWORK\" = local || { touch \"$APK2_TEST_MARKER\"; exit 99; }; exec \"$APK2_REAL_GIT\" -c \"$APK2_TEST_ALIAS\" \"$@\" ;;\nesac\nexec \"$APK2_REAL_GIT\" \"$@\"\n",
    )
    .unwrap();
    fs::set_permissions(shim, fs::Permissions::from_mode(0o755)).unwrap();
    let executable = Command::new("sh")
        .args(["-c", "command -v git"])
        .output()
        .unwrap();
    assert!(executable.status.success());
    let executable = String::from_utf8(executable.stdout).unwrap();
    let path = std::env::join_paths(
        std::iter::once(bin).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let marker = fixture.0.join("network-attempt");
    let call = |args: &[&str], network: &str| {
        Command::new(env!("CARGO_BIN_EXE_apk2"))
            .current_dir(&repo.0)
            .args(args)
            .env("PATH", &path)
            .env("APK2_REAL_GIT", executable.trim())
            .env("APK2_TEST_ALIAS", &alias)
            .env("APK2_TEST_NETWORK", network)
            .env("APK2_TEST_MARKER", &marker)
            .output()
            .unwrap()
    };
    let roots = [
        "--root",
        repo.0.to_str().unwrap(),
        "--identity",
        "github.com/example/pilot",
    ];
    let init = ["init"].into_iter().chain(roots).collect::<Vec<_>>();
    report(call(&init, "disabled"), 0, "PASS");
    let (header, hook) = POLICY.split_once("[hook]").unwrap();
    repo.policy(&format!(
        "{header}note = 'TASK.md'\naccepted_ref = 'refs/remotes/origin/main'\n[hook]{hook}{CHECK}"
    ));
    let note = repo.0.join("TASK.md");
    let contents = fs::read_to_string(&note)
        .unwrap()
        .replace("Ask the owner for the first task.", "Implement and submit.");
    fs::write(&note, &contents).unwrap();
    repo.commit();
    repo.git(&["push", "origin", "main:main"]);
    let view = || {
        let out = call(&["task", "view"], "disabled");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!marker.exists());
        String::from_utf8(out.stdout).unwrap()
    };
    let proposal = "refs/apk2/proposals/unit";
    let transfer = "refs/apk2/proposals/unit:refs/heads/apk2/unit";
    let input = repo.0.join("input");
    fs::write(&input, "proposed first\n").unwrap();
    report(propose(&repo, "unit", "First", &[]), 0, "PASS");
    let local = view();
    assert!(local.contains("unit: local, worktree matches"));
    assert!(local.contains("Transfer proposal unit with"));
    repo.git(&["push", "origin", transfer]);
    for name in ["zeta", "alpha"] {
        repo.git(&[
            "update-ref",
            &format!("refs/apk2/proposals/{name}"),
            proposal,
        ]);
    }
    let several = view();
    let action = several
        .lines()
        .find(|line| line.starts_with("Next action:"))
        .unwrap();
    assert!(
        action.find("Transfer proposal alpha").unwrap()
            < action.find("Transfer proposal zeta").unwrap()
    );
    assert!(!action.contains("Proposal unit is submitted"));
    for name in ["zeta", "alpha"] {
        repo.git(&["update-ref", "-d", &format!("refs/apk2/proposals/{name}")]);
    }
    let snapshot = || {
        (
            repo.git(&[
                "for-each-ref",
                "--format=%(refname) %(objectname) %(symref)",
            ]),
            repo.git(&["--no-optional-locks", "status", "--porcelain"]),
            fs::read(repo.0.join(".git/index")).unwrap(),
            fs::read(&note).unwrap(),
            fs::read(&input).unwrap(),
        )
    };
    let before = snapshot();
    let transferred = view();
    assert!(transferred.contains("unit: transferred, worktree matches"));
    assert!(transferred.contains("Proposal unit is submitted and waits for the owner's review and merge. Do not submit it again."));
    assert!(transferred.contains("Implement and submit."));
    assert_eq!(view(), transferred);
    assert_eq!(snapshot(), before);
    println!("{transferred}");

    fs::write(&input, "proposed second\n").unwrap();
    report(propose(&repo, "unit", "Second", &["--revise"]), 0, "PASS");
    let revision_action = format!(
        "Proposal unit has a revision that is not transferred yet. Transfer it with `git push origin {transfer}`. The open pull request then shows the revision."
    );
    let revised = view();
    assert!(revised.contains("unit: remote-differs, worktree matches"));
    assert!(
        revised.contains(&format!("Next action: {revision_action}")),
        "{revised}"
    );
    assert!(!revised.contains("Do not submit it again"));
    println!("Revised view:\n{revised}");

    repo.git(&[
        "update-ref",
        "refs/apk2/proposals/review",
        "refs/remotes/origin/apk2/unit",
    ]);
    repo.git(&[
        "push",
        "origin",
        "refs/apk2/proposals/review:refs/heads/apk2/review",
    ]);
    let mixed = view();
    assert!(mixed.contains("review: transferred"));
    let action = mixed
        .lines()
        .find(|line| line.starts_with("Next action:"))
        .unwrap();
    assert_eq!(action, format!("Next action: {revision_action}"));

    for name in ["zeta", "alpha"] {
        repo.git(&[
            "update-ref",
            &format!("refs/apk2/proposals/{name}"),
            proposal,
        ]);
    }
    let pending = view();
    let action = pending
        .lines()
        .find(|line| line.starts_with("Next action:"))
        .unwrap();
    let alpha = action.find("Transfer proposal alpha").unwrap();
    let unit = action.find(&revision_action).unwrap();
    let zeta = action.find("Transfer proposal zeta").unwrap();
    assert!(alpha < unit && unit < zeta, "{action}");
    for name in ["zeta", "alpha"] {
        repo.git(&["update-ref", "-d", &format!("refs/apk2/proposals/{name}")]);
    }

    fs::write(&input, "changed since proposal\n").unwrap();
    assert!(view().contains("unit: remote-differs, worktree differs (input)"));
    fs::write(&input, "proposed second\n").unwrap();
    repo.git(&["push", "origin", transfer]);
    let transferred_again = view();
    assert!(transferred_again.contains("unit: transferred, worktree matches"));
    let action = transferred_again
        .lines()
        .find(|line| line.starts_with("Next action:"))
        .unwrap();
    assert!(action.contains("Proposal unit is submitted and waits for the owner's review"));
    assert!(!action.contains("not transferred yet"));
    repo.git(&["push", bare, &format!("{proposal}:refs/heads/main")]);
    repo.git(&["-c", &alias, "fetch", "origin", "main"]);
    let merged = view();
    assert!(merged.contains("unit: merged"));
    assert!(!merged.contains("worktree"));
    assert!(merged.contains("Next action: Run `apk2 sync`."));
    let cache = repo.0.join("__pycache__");
    fs::create_dir(&cache).unwrap();
    fs::write(cache.join("x.pyc"), b"cache").unwrap();
    let sync = ["sync"].into_iter().chain(roots).collect::<Vec<_>>();
    report(call(&sync, "local"), 0, "PASS");
    assert_eq!(fs::read(cache.join("x.pyc")).unwrap(), b"cache");
    assert_eq!(repo.git(&["status", "--porcelain"]), "");
    assert!(view().contains("The task waits for the owner's next task."));
}

#[path = "rust_policy/s6.rs"]
mod s6;
