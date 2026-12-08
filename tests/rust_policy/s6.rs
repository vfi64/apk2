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
