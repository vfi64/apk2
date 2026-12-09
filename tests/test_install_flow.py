"""Exercise the unpacked apk2 release binary in two fresh clones."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


IDENTITY = "github.com/example/pilot"
ORIGIN = f"https://{IDENTITY}.git"


class PackagedInstallFlow(unittest.TestCase):
    def run_step(self, cwd, *args, expected=0, stdin=None):
        output = subprocess.run(args, cwd=cwd, input=stdin, text=True, capture_output=True)
        self.assertEqual(output.returncode, expected, f"{args}\n{output.stdout}\n{output.stderr}")
        return output.stdout.strip()

    def git(self, cwd, *args):
        return self.run_step(
            cwd, "git", "-c", "user.name=APK2 fixture", "-c", "user.email=fixture@example.invalid",
            "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null", *args,
        )

    def test_packed_binary_proposes_transfers_and_recovers_accepted_work(self):
        installed = os.environ.get("APK2_INSTALLED_BINARY")
        if not installed:
            self.skipTest("APK2_INSTALLED_BINARY not set to the unpacked release binary")
        binary = Path(installed).resolve(strict=True)
        self.assertTrue(binary.is_file() and os.access(binary, os.X_OK))
        with tempfile.TemporaryDirectory(prefix="apk2-install-flow-") as temporary:
            root = Path(temporary).resolve()
            bare, first, second = (root / name for name in ("origin.git", "first", "second"))
            self.git(root, "init", "--bare", "--initial-branch=main", bare)
            self.git(root, "clone", bare, first)
            self.git(first, "remote", "set-url", "origin", ORIGIN)
            self.git(first, "remote", "set-url", "--push", "origin", bare)
            self.git(first, "config", "user.name", "APK2 fixture")
            self.git(first, "config", "user.email", "fixture@example.invalid")
            (first / "record.txt").write_text("baseline\n", encoding="utf-8")
            self.git(first, "add", "--", "record.txt")
            self.git(first, "commit", "-qm", "Seed main (test fixture)")
            self.git(first, "push", "-u", "origin", "main")
            self.git(first, "symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/main")

            def apk(cwd, args, expected=0, stdin=None):
                return self.run_step(cwd, binary, *args, expected=expected, stdin=stdin)

            def result(cwd, args, state="PASS", expected=0):
                value = json.loads(apk(cwd, args, expected=expected))
                self.assertEqual(value["state"], state, value)
                return value

            options = ("--root", first, "--identity", IDENTITY)
            result(first, ["init", *options])
            config = json.loads((first / ".claude/settings.json").read_text(encoding="utf-8"))
            hook_command = config["hooks"]["PreToolUse"][0]["hooks"][0]["command"]
            empty_path = root / "empty-path"
            empty_path.mkdir()
            missing = subprocess.run(["/bin/sh", "-c", hook_command], cwd=first,
                                     env={**os.environ, "PATH": str(empty_path)}, capture_output=True, text=True)
            self.assertEqual(missing.returncode, 2, missing.stderr)
            policy = first / ".apk2/policy.toml"
            with policy.open("a", encoding="utf-8") as handle:
                handle.write('\n[checks.unit]\nrun = ["sh", "check.sh"]\n')
            checker = first / "check.sh"
            valid_check = 'test -s record.txt\n'
            checker.write_text(valid_check, encoding="utf-8")
            self.git(first, "add", "--", ".")
            self.git(first, "commit", "-qm", "Configure the policy (test fixture)")
            self.git(first, "push", "origin", "main")
            result(first, ["task", "check"])
            (first / "record.txt").write_text("verified change\n", encoding="utf-8")

            def proposal(cwd, name, *paths):
                base = self.git(cwd, "rev-parse", "HEAD")
                return ["propose", "--root", cwd, "--identity", IDENTITY, "--base", base,
                        "--source-ref", "refs/heads/main", "--proposal", name, "--message", name,
                        *(item for path in paths for item in ("--path", path))]

            first_proposal = result(first, proposal(first, "first", "record.txt"))
            self.assertEqual(first_proposal["outcome"], "DONE")
            checker.write_text("exit 1\n", encoding="utf-8")
            self.assertEqual(result(first, proposal(first, "broken", "check.sh"), "REJECTED", 1)["checks"],
                             [{"name": "unit", "exit": 1}])
            checker.write_text(valid_check, encoding="utf-8")
            result(first, ["task", "decide", "--decision", "Run the fixture", "--reason", "Owner selected it",
                           "--by", "example", "--evidence", "Test decision", "--next", "Review the record"])
            before_view = apk(first, ["task", "view"])
            self.assertIn("proposed — Run the fixture", before_view)
            final = result(first, proposal(first, "pilot", "record.txt", "TASK.md"))
            self.assertEqual(final["outcome"], "DONE")
            refspec = "refs/apk2/proposals/pilot:refs/heads/apk2/pilot"
            for shell, expected in (
                (f"git push origin {refspec}", 0), (f"git push --force origin {refspec}", 2),
                ("git commit -m x", 2), ("gh pr merge 1", 2),
            ):
                apk(first, ["hook", "claude"], expected,
                    json.dumps({"tool_name": "Bash", "cwd": str(first), "tool_input": {"command": shell}}))
            self.git(first, "push", "origin", refspec)
            # The fixture acts as the owner; Git rejects a non-fast-forward push.
            self.git(first, "push", bare, "refs/apk2/proposals/pilot:refs/heads/main")
            self.git(root, "clone", bare, second)
            self.git(second, "remote", "set-url", "origin", ORIGIN)
            self.git(second, "config", "user.name", "APK2 fixture")
            self.git(second, "config", "user.email", "fixture@example.invalid")
            self.assertEqual(self.git(second, "rev-parse", "HEAD"), final["commit"])
            after_view = apk(second, ["task", "view"])
            self.assertIn("accepted — Run the fixture", after_view)
            before_note = before_view.split("\n\n", 1)[1]
            after_note = after_view.split("\n\n", 1)[1]
            self.assertEqual(before_note.splitlines()[0], after_note.splitlines()[0])
            with (second / ".apk2/policy.toml").open("a", encoding="utf-8") as handle:
                handle.write("\n# protected change\n")
            result(second, proposal(second, "protected", ".apk2/policy.toml"), "BLOCKED", 3)
            settings = second / ".claude/settings.json"
            settings.write_text("{}\n", encoding="utf-8")
            result(second, proposal(second, "protected-hook", ".claude/settings.json"), "BLOCKED", 3)


if __name__ == "__main__":
    unittest.main(verbosity=2)
