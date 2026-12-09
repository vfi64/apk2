use super::{propose, report, Repo, CHECK, POLICY};
use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

struct Pilot {
    agent: Repo,
    owner: Repo,
}

impl Pilot {
    fn new() -> Self {
        let agent = Repo::new();
        let owner = Repo::new();
        let bare = owner.0.join("origin.git");
        let bare = bare.to_str().unwrap();
        owner.git(&["init", "--bare", "-b", "main", bare]);
        agent.git(&["remote", "set-url", "--push", "origin", bare]);
        agent.git(&["config", "user.name", "Fixture"]);
        agent.git(&["config", "user.email", "fixture@example.invalid"]);
        report(
            agent.apk2(
                &[
                    "init",
                    "--root",
                    agent.0.to_str().unwrap(),
                    "--identity",
                    "github.com/example/pilot",
                ],
                &[],
            ),
            0,
            "PASS",
        );
        agent.policy(&format!(
            "note='TASK.md'\naccepted_ref='refs/remotes/origin/main'\n{POLICY}{CHECK}"
        ));
        agent.commit();
        agent.git(&["push", "origin", "main:main"]);
        let shim = owner.0.join("git");
        fs::write(&shim, "#!/bin/sh\nif [ \"$1\" = fetch ] || [ \"$1\" = ls-remote ]; then exec \"$REAL_GIT\" -c \"$LOCAL_ORIGIN\" \"$@\"; fi\nexec \"$REAL_GIT\" \"$@\"\n").unwrap();
        fs::set_permissions(shim, fs::Permissions::from_mode(0o755)).unwrap();
        Self { agent, owner }
    }

    fn merge_proposal(&self) -> String {
        fs::write(self.agent.0.join("input"), "pilot change\n").unwrap();
        let proposal = report(propose(&self.agent, "pilot", "Pilot", &[]), 0, "PASS");
        self.agent.git(&[
            "push",
            "origin",
            "refs/apk2/proposals/pilot:refs/heads/apk2/pilot",
        ]);
        let bare = self.owner.0.join("origin.git");
        self.owner
            .git(&["fetch", bare.to_str().unwrap(), "refs/heads/apk2/pilot"]);
        self.owner
            .git(&["push", bare.to_str().unwrap(), "FETCH_HEAD:refs/heads/main"]);
        proposal["commit"].as_str().unwrap().to_owned()
    }

    fn sync(&self, code: i32, state: &str) -> Value {
        let git = Command::new("sh")
            .args(["-c", "command -v git"])
            .output()
            .unwrap();
        assert!(git.status.success());
        let paths = std::env::join_paths(
            std::iter::once(self.owner.0.clone())
                .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
        )
        .unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_apk2"))
            .current_dir(&self.agent.0)
            .args(["sync", "--root"])
            .arg(&self.agent.0)
            .args(["--identity", "github.com/example/pilot"])
            .env("REAL_GIT", String::from_utf8_lossy(&git.stdout).trim())
            .env(
                "LOCAL_ORIGIN",
                format!(
                    "url.{}.insteadOf=https://github.com/example/pilot.git",
                    self.owner.0.join("origin.git").display()
                ),
            )
            .env("PATH", paths)
            .output()
            .unwrap();
        report(output, code, state)
    }
}

#[test]
fn local_next_step_after_sync_blocks_the_next_sync() {
    let pilot = Pilot::new();
    pilot.merge_proposal();
    pilot.sync(0, "PASS");
    report(
        pilot
            .agent
            .apk2(&["task", "decide"], &["--next", "Wait for the owner"]),
        0,
        "PASS",
    );
    let path = pilot.agent.0.join("TASK.md");
    let edited = fs::read(&path).unwrap();
    assert_eq!(
        pilot.sync(3, "BLOCKED")["reason"],
        "checkout differs from the accepted commit: TASK.md"
    );
    assert_eq!(fs::read(path).unwrap(), edited);
}

impl Pilot {
    fn view(&self) -> String {
        let snapshot = || {
            (
                self.agent.git(&[
                    "for-each-ref",
                    "--format=%(refname) %(objectname) %(symref)",
                ]),
                self.agent
                    .git(&["--no-optional-locks", "status", "--porcelain"]),
                fs::read(self.agent.0.join(".git/index")).unwrap(),
                fs::read(self.agent.0.join("TASK.md")).unwrap(),
                fs::read(self.agent.0.join("input")).unwrap(),
            )
        };
        let before = snapshot();
        let out = self.agent.apk2(&["task", "view"], &[]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(snapshot(), before);
        String::from_utf8(out.stdout).unwrap()
    }
}

#[test]
fn archived_proposal_drives_view_until_owner_changes_note() {
    let pilot = Pilot::new();
    let repo = &pilot.agent;
    let commit = pilot.merge_proposal();
    repo.git(&["update-ref", "refs/apk2/merged/pilot", "HEAD"]);
    let sync = pilot.sync(0, "PASS");
    println!("ARCHIVE JSON\n{sync}");
    assert_eq!(
        sync["archived"],
        serde_json::json!(["refs/apk2/merged/pilot"])
    );
    assert_eq!(
        sync["deleted"],
        serde_json::json!(["refs/apk2/proposals/pilot"])
    );
    assert_eq!(repo.git(&["rev-parse", "refs/apk2/merged/pilot"]), commit);
    assert_eq!(repo.git(&["for-each-ref", "refs/apk2/proposals"]), "");
    assert_eq!(repo.git(&["status", "--porcelain"]), "");
    let view = pilot.view();
    println!("SYNCED VIEW\n{view}");
    assert!(view.contains(&format!("pilot: merged and synced ({commit})")));
    assert!(view.contains("Next action: Proposal pilot is merged. The note has not changed since. The task waits for the owner's next task. Do not start new work and do not edit the note."));
    assert_eq!(pilot.sync(0, "PASS")["archived"], serde_json::json!([]));

    // Equal dates sort by name. A newer commit wins even over an earlier name.
    repo.git(&["update-ref", "refs/apk2/merged/alpha", &commit]);
    assert!(pilot.view().contains("Proposal alpha is merged."));
    let bare = pilot.owner.0.join("origin.git");
    let bare = bare.to_str().unwrap();
    pilot.owner.git(&["checkout", "--detach", "FETCH_HEAD"]);
    let path = pilot.owner.0.join("TASK.md");
    let contents = fs::read_to_string(&path).unwrap().replace(
        "Ask the owner for the first task.",
        "Run the next experiment.",
    );
    fs::write(&path, contents).unwrap();
    pilot.owner.git(&["add", "TASK.md"]);
    pilot
        .owner
        .git(&["-c", "commit.gpgsign=false", "commit", "-qm", "Next task"]);
    pilot.owner.git(&["push", bare, "HEAD:main"]);
    pilot.sync(0, "PASS");
    let view = pilot.view();
    println!("UPDATED VIEW\n{view}");
    assert!(view.contains("Next action: Follow the note's next step."));
    assert!(view.contains("Run the next experiment."));
    let later = Command::new("git")
        .current_dir(&repo.0)
        .env("GIT_COMMITTER_DATE", "2099-01-01T00:00:00Z")
        .args(["commit-tree", "HEAD^{tree}", "-p", "HEAD", "-m", "Later"])
        .output()
        .unwrap();
    assert!(later.status.success());
    repo.git(&[
        "update-ref",
        "refs/apk2/merged/zeta",
        String::from_utf8_lossy(&later.stdout).trim(),
    ]);
    assert!(pilot.view().contains("Proposal zeta is merged."));
    fs::write(repo.0.join("input"), "new proposal\n").unwrap();
    report(propose(repo, "open", "Open", &[]), 0, "PASS");
    let view = pilot.view();
    assert!(view.contains("Transfer proposal open"));
    assert!(!view.contains("merged and synced"));
}

#[test]
fn decision_provenance_applies_to_new_and_replacement_rows() {
    let pilot = Pilot::new();
    let repo = &pilot.agent;
    let path = repo.0.join("TASK.md");
    let decide = |by, replace| {
        let mut args = vec![
            "--decision",
            if replace {
                "Repeat the pilot"
            } else {
                "Use the fixture"
            },
            "--reason",
            "Repeatable",
            "--by",
            by,
            "--evidence",
            "Pilot",
        ];
        if replace {
            args.extend(["--supersedes", "9"]);
        }
        repo.apk2(&["task", "decide"], &args)
    };
    for replace in [false, true] {
        for invalid in ["Owner", "Example", "jemand"] {
            let before = fs::read(&path).unwrap();
            let output = decide(invalid, replace);
            assert!(String::from_utf8_lossy(&output.stderr).contains("--by"));
            report(output, 3, "BLOCKED");
            assert_eq!(fs::read(&path).unwrap(), before);
        }
        report(decide("example", replace), 0, "PASS");
        report(decide("agent", replace), 0, "PASS");
    }
    let view = pilot.view();
    println!("ASSUMPTION VIEW\n{view}");
    assert!(view.contains("proposed [agent assumption]"));
    assert!(view.contains("Unmerged agent assumptions: 2. The owner confirms them by merging."));
    pilot.merge_proposal();
    pilot.sync(0, "PASS");
    let view = pilot.view();
    assert!(view.contains("accepted [agent assumption]"));
    assert!(!view.contains("Unmerged agent assumptions:"));
}
